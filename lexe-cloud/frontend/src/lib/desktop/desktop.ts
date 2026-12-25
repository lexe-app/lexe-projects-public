/**
 * The steps of opening a desktop (`lexe_cloud_core::session`): verify the
 * host in the browser, with the wasm build of `lexe-cloud-attest`, then
 * agree a key with hostd against the attested certificate's key and open
 * the sealed channel. A host that fails either step never gets a channel.
 * A host that doesn't know the desktop yet first gets the host secret
 * derived from the root secret, sealed by the same wasm to a key the
 * attested certificate's key signed (`lexe_cloud_core::provision`);
 * `open.ts` puts the steps together.
 */

import { bytesToHex, hexToBytes } from "@noble/hashes/utils.js";
import type { VerifiedDesktop } from "../../../wasm/lexe_cloud_wasm.js";
import { ApiError, type Desktop, ErrorCode, type Measurements } from "../api";
import { deriveUserKey, type UserKey } from "../keys";
import type { ImageRelease } from "../transparency/api";
import {
  type Floor,
  getAttestation,
  getTenant,
  type LogPolicy,
  type ProvisionKeyRequest,
  postProvision,
  postProvisionKey,
  postSession,
  type RelayedAttestation,
  type Stream,
  streamUrl,
  type TrustPolicy,
} from "./api";
import { SealedChannel } from "./channel";
import { openDesktop, type Step } from "./open";
import { trustPolicy } from "./policy";
import { agree, newClientKey, signRequest } from "./session";

/** The verifier's `Verified`: what the browser proved about the host. */
export interface Verified {
  /** The release the host claims, which its measurements prove. */
  release: string;
  /** Only the desktop verifier reports admission. Fake evidence gives none. */
  admission?: "legacy" | "mode" | "wake" | null;
  /** `null` for a fake host. */
  platform: "azure_cvm" | "tdx" | null;
  /** The trusted release the measurements match, if the policy names one. */
  image: ImageRelease | null;
  /** What the host measured; `null` for a fake host. */
  measurements: Measurements | null;
  /**
   * What the host's TPM records of its role, if its quote covers the
   * register; `null` for a fake host, and for one whose release predates the
   * register.
   */
  role: RecordedRole | null;
  proof_of_cloud: string | null;
  tcb_status: string | null;
  floor: Floor | null;
  /** The attested certificate's key, a DER SubjectPublicKeyInfo in hex. */
  tls_spki: string;
  /** The same key's uncompressed P-256 point in hex, as the CLI prints a
   * key host's: how a person tells key hosts apart. */
  cert_key: string;
  /** The host's VM, by its AK certificate, hex, if its evidence names one. */
  vm: string | null;
}

/** What a host's role register records (`lexe_cloud_core::role`). */
export type RecordedRole = "unset" | "other" | { role: "kms" | "tenant" };

/** Only a client build can require admission. */
const REQUIRE_ADMISSION = false;

/** Placement IDs are proposals. The account comes from this device. */
export interface Wake {
  readonly owner: string;
  readonly container_id: string;
  readonly instance_id: string;
  readonly data_disk_id: string;
}

export function desktopWake(desktop: Desktop, user: UserKey): Wake {
  if (!desktop.placement) throw new Error("Your desktop has no host");
  return Object.freeze({
    owner: user.userPk,
    container_id: desktop.placement.tenant_id,
    instance_id: desktop.instance_id,
    data_disk_id: desktop.data_disk_id,
  });
}

/** A host the browser verified, and the nonce it verified it with. */
export interface Attested {
  nonce: string;
  host: Verified;
  /** What the browser verified it by. */
  policy: TrustPolicy;
  /**
   * The release the desktop moves to at its next wake, if newer than the
   * host's, as the control plane says: shown, never trusted.
   */
  newerRelease: string | null;
}

/**
 * Where this browser keeps its floor in `log`: the newest release it
 * accepted from that log, so that trust in it never rolls back. Each log,
 * named by its origin and key, has its own, so a new log starts with none.
 */
export function floorKey(log: LogPolicy): string {
  return `lexe-cloud.release-floor:${log.log_name}:${log.log_key}`;
}

type Wasm = typeof import("../../../wasm/lexe_cloud_wasm.js");

/**
 * The verifier didn't load, as when the server no longer has this tab's
 * build of it after a deploy.
 */
export class VerifierLoadError extends Error {
  constructor(cause: unknown) {
    super(
      "Your browser couldn't load what checks your desktop's host. Check your connection and try again.",
      { cause },
    );
  }
}

/** The verifier, loaded on first use. */
let wasm: Promise<Wasm> | undefined;

export function loadWasm(): Promise<Wasm> {
  wasm ??= import("../../../wasm/lexe_cloud_wasm.js")
    .then(async (m) => {
      await m.default();
      return m;
    })
    .catch((e) => {
      console.error("Loading the verifier:", e);
      // The next use tries again.
      wasm = undefined;
      throw new VerifierLoadError(e);
    });
  return wasm;
}

/** A fresh random nonce, hex, for a host to answer. */
export function newNonce(): string {
  return bytesToHex(crypto.getRandomValues(new Uint8Array(32)));
}

function inputs(
  relayed: RelayedAttestation,
  nonce: string,
  policy: TrustPolicy,
) {
  return [
    JSON.stringify(relayed.doc),
    nonce,
    tlsCertBytes(relayed),
    JSON.stringify(policy),
    JSON.stringify(relayed.collateral),
  ] as const;
}

/** Public inspection uses the built-in policy without private floors. */
export async function verifyAttestation(
  relayed: RelayedAttestation,
  nonce: string,
  policy: TrustPolicy,
  expect: "desktop_mode" | "kms_host",
  required = REQUIRE_ADMISSION,
): Promise<Verified> {
  const wasm = await loadWasm();
  const args = inputs(relayed, nonce, policy);
  const json =
    expect === "kms_host"
      ? wasm.verify(...args, true)
      : wasm.verify_desktop_mode(...args, required);
  return JSON.parse(json);
}

/** Private desktop and key host checks share a floor for each log. */
async function verifyPrivate<T extends { host: Verified }>(
  fetch: (nonce: string) => Promise<RelayedAttestation>,
  verify: (wasm: Wasm, args: ReturnType<typeof inputs>) => T,
): Promise<Attested & T> {
  const nonce = newNonce();
  const relayed = await fetch(nonce);
  const policy = trustPolicy(relayed.policy);
  const wasm = await loadWasm();
  const log = policy.kind === "log" ? policy.policy : null;
  const key = log && floorKey(log);

  // Read, verify and persist synchronously. Without Web Locks this still
  // serializes one tab's checks, but cannot exclude checks in other tabs.
  const check = () => {
    if (key && log) {
      const floor = localStorage.getItem(key);
      if (floor !== null) log.floor = JSON.parse(floor);
    }
    const result = verify(wasm, inputs(relayed, nonce, policy));
    if (key && result.host.floor) {
      localStorage.setItem(key, JSON.stringify(result.host.floor));
    }
    return { ...result, nonce, policy, newerRelease: relayed.newer_release };
  };
  return key && navigator.locks ? navigator.locks.request(key, check) : check();
}

/** The key service always requires the KMS role. */
export function verifyKeyHost(
  fetch: (nonce: string) => Promise<RelayedAttestation>,
): Promise<Attested> {
  return verifyPrivate(fetch, (wasm, args) => ({
    host: JSON.parse(wasm.verify(...args, true)) as Verified,
  }));
}

function verifyWake(token: string, wake: Wake, required = REQUIRE_ADMISSION) {
  return verifyPrivate(
    (nonce) => getAttestation(token, wake.instance_id, nonce),
    (wasm, args) => {
      const handle = wasm.verify_desktop_wake(
        ...args,
        JSON.stringify(wake),
        required,
      );
      return { handle, host: JSON.parse(handle.report()) as Verified };
    },
  );
}

/** Display checks cannot be reused to open a channel. */
export async function verifyHost(token: string, wake: Wake): Promise<Attested> {
  const { handle, ...attested } = await verifyWake(token, wake);
  handle.free();
  return attested;
}

/** The DER certificate the host presented to the relay. */
export function tlsCertBytes(relayed: RelayedAttestation): Uint8Array {
  return Uint8Array.from(atob(relayed.tls_cert), (c) => c.charCodeAt(0));
}

function keyRequest(handle: VerifiedDesktop): ProvisionKeyRequest {
  return JSON.parse(handle.key_request());
}

/** Both channels take their challenge, placement and certificate from
 * the handle that also seals the provision request. */
async function openChannel(
  token: string,
  userKey: UserKey,
  handle: VerifiedDesktop,
  stream: Stream,
): Promise<SealedChannel> {
  if (userKey.userPk !== handle.owner())
    throw new Error("Desktop owner changed");
  const { tenant_id, instance_id, nonce } = keyRequest(handle);
  const host: Verified = JSON.parse(handle.report());
  const clientKey = await newClientKey();
  const request = signRequest(userKey, tenant_id, clientKey.publicKey, nonce);
  // An enforcing image must sign for this stream alone. Older hosts
  // still speak the original unbound protocol.
  if (host.admission === "wake") {
    request.stream = stream === "desktop" ? "screen" : "sound";
  }
  const response = await postSession(token, instance_id, request);
  const tlsSpki = hexToBytes(host.tls_spki) as Uint8Array<ArrayBuffer>;
  const key = await agree(request, response, clientKey, tlsSpki);
  const url = streamUrl(instance_id, stream, response.session_id);
  return new SealedChannel(new WebSocket(url), key);
}

/** Every open, including a reconnect, verifies a fresh report. */
export async function connectDesktop(
  wake: Wake,
  awake: boolean,
  rootSecret: Uint8Array,
  token: () => Promise<string>,
  onStep: (step: Step) => void,
  required = REQUIRE_ADMISSION,
) {
  const user = deriveUserKey(rootSecret);
  if (user.userPk !== wake.owner) throw new Error("Desktop owner changed");
  const instance = wake.instance_id;
  const opened = await openDesktop({
    awake,
    verify: async () => verifyWake(await token(), wake, required),
    session: async ({ handle }) =>
      openChannel(await token(), user, handle, "desktop"),
    tenant: async () => getTenant(await token(), instance),
    provisionKey: async ({ handle }) =>
      postProvisionKey(await token(), instance, keyRequest(handle)),
    seal: async ({ handle }, key) => {
      try {
        // As before, a disk signed as existing may never be formatted.
        return JSON.parse(handle.seal(JSON.stringify(key), rootSecret, false));
      } catch (cause) {
        throw new Error(
          "Your desktop's host failed a security check, so your browser didn't send it your desktop's key. Try again, and if it keeps failing, contact Lexe.",
          { cause },
        );
      }
    },
    provision: async (sealed) => {
      try {
        await postProvision(await token(), instance, sealed);
      } catch (e) {
        if (!(e instanceof ApiError && e.code === ErrorCode.Rejection)) throw e;
        throw new Error(
          "Opening your desktop was started again in another tab. Try again.",
        );
      }
    },
    onStep,
  });
  const { handle, ...attested } = opened.host;
  const openSound = async () =>
    openChannel(await token(), user, handle, "audio");
  return { attested, channel: opened.channel, openSound };
}
