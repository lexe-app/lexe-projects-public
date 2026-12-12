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
import type { Measurements } from "../api";
import type { UserKey } from "../keys";
import type { ImageRelease } from "../transparency/api";
import {
  type Floor,
  getAttestation,
  type LogPolicy,
  type ProvisionKeyRequest,
  type ProvisionKeyResponse,
  postSession,
  type RelayedAttestation,
  type SealedProvisionRequest,
  type Stream,
  streamUrl,
  type TrustPolicy,
} from "./api";
import { SealedChannel } from "./channel";
import { trustPolicy } from "./policy";
import { agree, newClientKey, signRequest } from "./session";

/** The verifier's `Verified`: what the browser proved about the host. */
export interface Verified {
  /** The release the host claims, which its measurements prove. */
  release: string;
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

/** The hosts a check accepts: any host, or a KMS host alone, whose TPM
 * records that role. */
export type Expect = "any_host" | "kms_host";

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

/** Verifies the host of desktop `instanceId` through the relay. */
export function verifyHost(
  token: string,
  instanceId: string,
): Promise<Attested> {
  return verifyRelayed(
    (nonce) => getAttestation(token, instanceId, nonce),
    "any_host",
  );
}

/** A fresh random nonce, hex, for a host to answer. */
export function newNonce(): string {
  return bytesToHex(crypto.getRandomValues(new Uint8Array(32)));
}

/**
 * Verifies the host whose attestation `fetch` relays for a fresh nonce, as
 * `expect` names, by the site's built-in log and this browser's floor in
 * it, which it then raises.
 */
export async function verifyRelayed(
  fetch: (nonce: string) => Promise<RelayedAttestation>,
  expect: Expect,
): Promise<Attested> {
  const nonce = newNonce();
  const relayed = await fetch(nonce);

  const policy = trustPolicy(relayed.policy);
  const log = policy.kind === "log" ? policy.policy : null;
  if (log) {
    const floor = localStorage.getItem(floorKey(log));
    if (floor) log.floor = JSON.parse(floor);
  }

  const host = await verifyAttestation(relayed, nonce, policy, expect);
  if (log && host.floor) {
    localStorage.setItem(floorKey(log), JSON.stringify(host.floor));
  }
  return { nonce, host, policy, newerRelease: relayed.newer_release };
}

/**
 * Verifies `relayed`, a host's answer to `nonce`, by `policy`, as `expect`
 * names, with the wasm verifier: what it proved, or throws why the host is
 * not trusted.
 */
export async function verifyAttestation(
  relayed: RelayedAttestation,
  nonce: string,
  policy: TrustPolicy,
  expect: Expect,
): Promise<Verified> {
  const { verify } = await loadWasm();
  const json = verify(
    JSON.stringify(relayed.doc),
    nonce,
    tlsCertBytes(relayed),
    JSON.stringify(policy),
    JSON.stringify(relayed.collateral),
    expect === "kms_host",
  );
  return JSON.parse(json);
}

/** The DER certificate the host presented to the relay. */
export function tlsCertBytes(relayed: RelayedAttestation): Uint8Array {
  return Uint8Array.from(atob(relayed.tls_cert), (c) => c.charCodeAt(0));
}

/**
 * Agrees a session key with the verified host for `tenantId`'s desktop and
 * opens its `stream`'s channel, which is still connecting: its screen, or
 * its sound, each under a session of its own. Throws, opening nothing, if
 * the host's signature doesn't verify against the attested certificate.
 */
export async function openChannel(
  token: string,
  userKey: UserKey,
  instanceId: string,
  tenantId: string,
  attested: Attested,
  stream: Stream = "desktop",
): Promise<SealedChannel> {
  const clientKey = await newClientKey();
  const request = signRequest(
    userKey,
    tenantId,
    clientKey.publicKey,
    attested.nonce,
  );
  const response = await postSession(token, instanceId, request);
  const tlsSpki = hexToBytes(attested.host.tls_spki) as Uint8Array<ArrayBuffer>;
  const key = await agree(request, response, clientKey, tlsSpki);
  const url = streamUrl(instanceId, stream, response.session_id);
  return new SealedChannel(new WebSocket(url), key);
}

/**
 * `rootSecret`, sealed to the key hostd answered `request` with, for the
 * verified host alone. The host refuses a blank disk where it signed that
 * the disk has data, and formats any other. Throws, sealing nothing, unless
 * the attested certificate's key signed the key.
 */
export async function sealRootSecret(
  attested: Attested,
  request: ProvisionKeyRequest,
  key: ProvisionKeyResponse,
  rootSecret: Uint8Array,
): Promise<SealedProvisionRequest> {
  const { seal_provision } = await loadWasm();
  // The wasm expects data where the host signed that the disk has some.
  // Elsewhere, a blank disk is formatted, as is one that arrives blank.
  const expectExisting = false;
  try {
    const sealed = seal_provision(
      JSON.stringify(request),
      JSON.stringify(key),
      attested.host.tls_spki,
      rootSecret,
      expectExisting,
    );
    return JSON.parse(sealed);
  } catch (e) {
    console.error("Not sealing the host secret:", e);
    throw new Error(
      "Your desktop's host failed a security check, so your browser didn't send it your desktop's key. Try again, and if it keeps failing, contact Lexe.",
    );
  }
}
