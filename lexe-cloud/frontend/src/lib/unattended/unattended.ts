/**
 * Unattended wakes (`lexe_cloud_core::kms`): this browser leaves the
 * user's host secret with lexe.cloud's key service, sealed to a key host it
 * verified, so that the desktop's sponsor may wake the desktop with nobody
 * present; it takes it back; and it reads, and keeps, the record of each
 * time the key service gave it to a host.
 *
 * A deposit is the key host's that holds it: this browser pins that host's
 * certificate key, which is new at every start of its hostd, and counts what
 * a key host signs about the deposit only from that key. When the key host
 * it reaches is another, it follows that host's links from the pin: if they
 * lead there, the deposit moved there by a handoff, and so does the pin.
 * Otherwise, as after a key host went with no handoff, or a control plane
 * that sends it elsewhere, the deposit is an earlier copy, which lasts until
 * it expires.
 */

import { type Desktop, putUnattended, type Timestamp } from "../api";
import { type Attested, loadWasm, verifyRelayed } from "../desktop/desktop";
import { deriveUserKey } from "../keys";
import {
  type DepositKeyRequest,
  type DepositState,
  getHandoffs,
  getKeyHostAttestation,
  type KeyHostId,
  postDeposit,
  postDepositKey,
  postRecords,
  type Records,
  type RecordsRequest,
  type ReleaseRecord,
} from "./api";

/** How many releases this browser keeps a record of, the latest. */
const MAX_KEPT = 200;

/** A P-256 key's DER SubjectPublicKeyInfo in hex, before its point. */
const SPKI_PREFIX = "3059301306072a8648ce3d020106082a8648ce3d030107034200";

/** A copy of the deposit: the key host that holds it, and until when. */
export interface Copy {
  /** The key host's certificate key, as the verifier's `cert_key`. */
  cert_key: string;
  /** Its VM, by its AK certificate. */
  vm: string | null;
  expires_at: Timestamp;
}

/** What the user sees of their unattended wakes. */
export interface Unattended {
  /** The deposit, as the key host that holds it signed it. */
  deposit: DepositState | null;
  /** The key host this browser reached, by its certificate key. */
  keyHost: string;
  /** Copies on key hosts this browser no longer reaches, until they expire. */
  earlier: Copy[];
  /** The releases read so far, oldest first. */
  releases: ReleaseRecord[];
  /** The user turned unattended wakes off in another browser since this
   * one last left the deposit, so it no longer does. */
  offElsewhere: boolean;
  /** This browser has no record of a deposit, though the user may have
   * made one from another browser or app, which only that one can see. */
  unpinned: boolean;
}

/** What this browser keeps of the user's unattended wakes. */
export interface Kept {
  /** Whether the user turned them on in this browser. */
  wants: boolean;
  /** The key host that holds the deposit this browser left, if any. */
  pin: Copy | null;
  earlier: Copy[];
  releases: ReleaseRecord[];
}

/**
 * `kept` and `read`, each release once, oldest first, the latest
 * [`MAX_KEPT`] of them. A release is named by its time and tenant.
 */
export function mergeReleases(
  kept: ReleaseRecord[],
  read: ReleaseRecord[],
): ReleaseRecord[] {
  const byId = new Map<string, ReleaseRecord>();
  for (const record of [...kept, ...read]) {
    byId.set(`${record.at}:${record.tenant_id}`, record);
  }
  const merged = [...byId.values()].sort((a, b) => a.at - b.at);
  return merged.slice(-MAX_KEPT);
}

/**
 * `kept` once this browser reaches the key host `here`, at `now`: a pin on
 * another key host moves to `here` if `here`'s links lead there from it
 * (`handedOff`), as the deposit did, until the same expiry. Otherwise it is
 * an earlier copy now, unless `here` is a later hostd on the same VM, whose
 * start dropped it. Expired copies go.
 */
export function moveTo(
  kept: Kept,
  here: Copy,
  now: Timestamp,
  handedOff: boolean,
): Kept {
  const { pin } = kept;
  const moved = pin !== null && pin.cert_key !== here.cert_key;
  const lost = moved && !handedOff;
  const restarted = lost && pin.vm !== null && pin.vm === here.vm;
  const earlier = lost && !restarted ? [...kept.earlier, pin] : kept.earlier;
  const followed =
    moved && handedOff ? { ...here, expires_at: pin.expires_at } : null;
  return {
    ...kept,
    pin: moved ? followed : pin,
    earlier: earlier.filter((copy) => copy.expires_at > now),
  };
}

/** Whether `deposit`, which this browser left, is past half its life. */
export function isDue(deposit: DepositState, now: Timestamp): boolean {
  const half = (deposit.expires_at - deposit.deposited_at) / 2;
  return now >= deposit.expires_at - half;
}

/**
 * Reads the deposit and its releases, and leaves the deposit again if the
 * user wants unattended wakes, in this browser and as the backend last
 * heard, and this browser's copy is gone, as after a key host went with no
 * handoff, or is past half its life. The backend's wish only ever stops a
 * browser: one turned off elsewhere stops here too. Never replaces a
 * deposit this browser didn't leave that names a tenant service, which this
 * page doesn't know.
 */
export async function syncUnattended(
  token: string,
  rootSecret: Uint8Array,
  desktop: Desktop,
): Promise<Unattended> {
  const { attested, here, owner, kept } = await reach(token, rootSecret);
  const records = await readRecords(token, rootSecret, attested);
  kept.releases = mergeReleases(kept.releases, records.releases);

  const synced = sync(kept, records.deposit, desktop.unattended, now());
  let { deposit } = synced;
  if (synced.redeposit) {
    deposit = await depositAt(token, rootSecret, attested, desktop);
    synced.kept.pin = { ...here, expires_at: deposit!.expires_at };
  }
  save(owner, synced.kept);
  const { earlier, releases } = synced.kept;
  const { offElsewhere, unpinned } = synced;
  const keyHost = here.cert_key;
  return { deposit, keyHost, earlier, releases, offElsewhere, unpinned };
}

/**
 * [`syncUnattended`]'s decisions, from what this browser keeps, what the
 * key host it reaches holds, `held`, and the backend's `wish`, at `now`:
 * what it keeps then, whether to deposit again, and whether the user may
 * have a deposit that this browser has no record of.
 */
export function sync(
  kept: Kept,
  held: DepositState | null,
  wish: boolean,
  now: Timestamp,
): {
  kept: Kept;
  deposit: DepositState | null;
  redeposit: boolean;
  offElsewhere: boolean;
  unpinned: boolean;
} {
  // What the key host holds counts as this browser's copy only from the
  // pinned key.
  let pin =
    kept.pin && held ? { ...kept.pin, expires_at: held.expires_at } : null;
  const offElsewhere = kept.wants && !wish;
  const wants = kept.wants && wish;
  const foreign = !pin && held?.service != null;
  const due = pin !== null && held !== null && isDue(held, now);
  const redeposit = wants && !foreign && (!pin || due);
  if (redeposit) pin = null;
  return {
    kept: { ...kept, wants, pin },
    deposit: held,
    redeposit,
    offElsewhere,
    unpinned: !pin && !redeposit && wish,
  };
}

/**
 * Turns unattended wakes on, leaving the deposit with the key host for
 * `desktop`, or off, withdrawing it, as the backend then keeps the wish for
 * the user's other browsers. What the key host then holds, as it signed it,
 * with any earlier copies, which a withdrawal here doesn't reach.
 */
export async function setUnattended(
  token: string,
  rootSecret: Uint8Array,
  desktop: Desktop,
  on: boolean,
): Promise<Unattended> {
  await putUnattended(token, on);
  const { attested, here, owner, kept } = await reach(token, rootSecret);
  const unpinned = !on && !kept.pin;
  const deposit = await depositAt(
    token,
    rootSecret,
    attested,
    on ? desktop : null,
  );
  kept.wants = on;
  kept.pin = deposit && { ...here, expires_at: deposit.expires_at };
  save(owner, kept);
  const { earlier, releases } = kept;
  const keyHost = here.cert_key;
  return {
    deposit,
    keyHost,
    earlier,
    releases,
    offElsewhere: false,
    unpinned,
  };
}

/**
 * What this browser keeps of the user's unattended wakes, without the key
 * service: the releases it has read and the earlier copies still alive, as
 * when the key service can't be reached.
 */
export function keptView(
  rootSecret: Uint8Array,
): Pick<Unattended, "earlier" | "releases"> {
  const { earlier, releases } = load(deriveUserKey(rootSecret).userPk);
  const at = now();
  return { earlier: earlier.filter((copy) => copy.expires_at > at), releases };
}

/** Verifies the KMS host as one, and moves what this browser keeps to it. */
async function reach(token: string, rootSecret: Uint8Array) {
  const attested = await verifyRelayed(
    (nonce) => getKeyHostAttestation(token, nonce),
    "kms_host",
  );
  const { cert_key, vm } = attested.host;
  const here = { cert_key, vm, expires_at: 0 };
  const owner = deriveUserKey(rootSecret).userPk;
  const loaded = load(owner);
  const handedOff = await leadsHere(token, loaded.pin, here);
  const kept = moveTo(loaded, here, now(), handedOff);
  return { attested, here: { cert_key, vm }, owner, kept };
}

/**
 * Whether the links of the key host this browser verified, `here`, lead
 * there from `pin`, the last naming both its certificate key and its VM:
 * the deposit moved there by a handoff. Asks only when the pin is another
 * key host's.
 */
async function leadsHere(
  token: string,
  pin: Copy | null,
  here: Pick<Copy, "cert_key" | "vm">,
): Promise<boolean> {
  if (pin === null || pin.cert_key === here.cert_key) return false;
  const handoffs = await getHandoffs(token);
  const { follow } = await loadWasm();
  try {
    const json = follow(pin.cert_key, JSON.stringify(handoffs));
    const reached: KeyHostId | null = JSON.parse(json);
    return reached?.cert_key === here.cert_key && reached.vm === here.vm;
  } catch (e) {
    console.error("The key service's links failed their check:", e);
    return false;
  }
}

/**
 * Leaves `rootSecret`'s host secret with the verified key host, for
 * `desktop`, with no tenant service, or withdraws it there for `null`.
 * Returns what it then holds, as it signed it. Throws, leaving nothing,
 * unless the key host passes the browser's checks and releases deposits by
 * the release log the site trusts hosts by.
 */
async function depositAt(
  token: string,
  rootSecret: Uint8Array,
  attested: Attested,
  desktop: Desktop | null,
): Promise<DepositState | null> {
  const owner = deriveUserKey(rootSecret).userPk;
  const request: DepositKeyRequest = { owner, nonce: attested.nonce };
  const key = await postDepositKey(token, request);
  const terms = JSON.stringify(
    desktop && {
      instance_id: desktop.instance_id,
      data_disk_id: desktop.data_disk_id,
      service: null,
    },
  );

  const { seal_deposit, check_deposit } = await loadWasm();
  const spki = attested.host.tls_spki;
  const [requestJson, keyJson] = [JSON.stringify(request), JSON.stringify(key)];
  let sealed: string;
  try {
    const policy = JSON.stringify(attested.policy);
    sealed = seal_deposit(
      requestJson,
      keyJson,
      spki,
      policy,
      rootSecret,
      terms,
    );
  } catch (e) {
    console.error("Not sealing the deposit:", e);
    throw new Error(
      "lexe.cloud's key service failed a security check, so your browser didn't leave your desktop's key with it. Contact Lexe.",
    );
  }
  const answer = await postDeposit(token, JSON.parse(sealed));
  try {
    const answerJson = JSON.stringify(answer);
    const state = check_deposit(
      requestJson,
      keyJson,
      spki,
      rootSecret,
      terms,
      answerJson,
    );
    return JSON.parse(state);
  } catch (e) {
    console.error("The key service's answer failed its check:", e);
    throw new Error(
      "lexe.cloud's key service didn't confirm the change. Try again, and if it keeps failing, contact Lexe.",
    );
  }
}

/** What the verified key host holds and did for the user, as it signed it. */
async function readRecords(
  token: string,
  rootSecret: Uint8Array,
  attested: Attested,
): Promise<Records> {
  const { sign_records, check_records } = await loadWasm();
  const requestJson = sign_records(rootSecret, attested.nonce);
  const request: RecordsRequest = JSON.parse(requestJson);
  const response = await postRecords(token, request);
  try {
    const responseJson = JSON.stringify(response);
    const spki = attested.host.tls_spki;
    return JSON.parse(check_records(requestJson, responseJson, spki));
  } catch (e) {
    console.error("The key service's records failed their check:", e);
    throw new Error(
      "lexe.cloud's key service sent a record your browser couldn't check. Contact Lexe.",
    );
  }
}

/** Where this browser keeps what it knows of `owner`'s unattended wakes. */
function storageKey(owner: string): string {
  return `lexe-cloud.unattended:${owner}`;
}

function load(owner: string): Kept {
  const json = localStorage.getItem(storageKey(owner));
  const empty = { wants: false, pin: null, earlier: [], releases: [] };
  const kept: Kept = json ? { ...empty, ...JSON.parse(json) } : empty;
  return {
    ...kept,
    pin: kept.pin && upgrade(kept.pin),
    earlier: kept.earlier.map(upgrade),
  };
}

/** `copy`, if kept before copies named their key host by its point, as
 * then by its SPKI, which ends in it. */
function upgrade(copy: Copy & { tls_spki?: string }): Copy {
  const { tls_spki, ...rest } = copy;
  if (tls_spki === undefined) return copy;
  return { ...rest, cert_key: tls_spki.replace(SPKI_PREFIX, "") };
}

function save(owner: string, kept: Kept): void {
  localStorage.setItem(storageKey(owner), JSON.stringify(kept));
}

function now(): Timestamp {
  return Math.floor(Date.now() / 1000);
}
