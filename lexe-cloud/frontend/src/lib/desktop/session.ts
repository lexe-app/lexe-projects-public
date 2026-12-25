/**
 * The browser's side of a desktop session, `lexe_cloud_core::session`: the
 * request the user key signs, the check of hostd's signed answer against the
 * attested certificate's key, the key both ends derive, and the AES-256-GCM
 * framing of the desktop stream (core's `Sealer` and `Opener`). It must
 * agree with the Rust side bit for bit; `session.test.ts` pins the shared
 * vectors. P-256 and AES-GCM are WebCrypto's; the user key is ed25519.
 */

import * as ed from "@noble/ed25519";
import {
  bytesToHex,
  concatBytes,
  hexToBytes,
  utf8ToBytes,
} from "@noble/hashes/utils.js";
import type { UserKey } from "../keys";

/** Prefixes what the user key signs in a `SessionRequest`. */
const REQUEST_DOMAIN = utf8ToBytes("lexe.cloud/session/v1");

/** Core signs a separate domain and stream tag for bound sessions. */
const TRANSCRIPT_DOMAIN = utf8ToBytes("lexe.cloud session v1");
const BOUND_DOMAIN = utf8ToBytes("lexe.cloud session v2");

/** `SessionKey::HKDF_SALT`: the label, zero-padded to 32 bytes. */
const HKDF_SALT = (() => {
  const salt = new Uint8Array(32);
  salt.set(utf8ToBytes("LEXE-REALM::Session"));
  return salt;
})();

const ECDH: EcKeyImportParams = { name: "ECDH", namedCurve: "P-256" };
const ECDSA: EcKeyImportParams = { name: "ECDSA", namedCurve: "P-256" };

/** `POST /session`'s body. Hex throughout. */
export interface SessionRequest {
  tenant_id: string;
  client_pk: string;
  nonce: string;
  user_sig: string;
  stream?: "screen" | "sound";
}

/** hostd's answer. Hex throughout. */
export interface SessionResponse {
  session_id: string;
  host_pk: string;
  sig: string;
}

/** Which way a desktop message travels: part of its nonce. */
export const Direction = { ClientToHost: 0, HostToClient: 1 } as const;
export type Direction = (typeof Direction)[keyof typeof Direction];

/** An ephemeral ECDH key pair and its raw public key (65 bytes). */
export interface ClientKey {
  privateKey: CryptoKey;
  publicKey: Uint8Array;
}

/** A fresh ephemeral P-256 key for one session. */
export async function newClientKey(): Promise<ClientKey> {
  const pair = await crypto.subtle.generateKey(ECDH, false, ["deriveBits"]);
  const raw = await crypto.subtle.exportKey("raw", pair.publicKey);
  return { privateKey: pair.privateKey, publicKey: new Uint8Array(raw) };
}

/** `SessionRequest::sign`: asks for `tenantId`'s desktop with `clientPk`. */
export function signRequest(
  key: UserKey,
  tenantId: string,
  clientPk: Uint8Array,
  nonce: string,
): SessionRequest {
  const message = concatBytes(
    REQUEST_DOMAIN,
    hexToBytes(nonce),
    hexToBytes(tenantId),
    clientPk,
  );
  return {
    tenant_id: tenantId,
    client_pk: bytesToHex(clientPk),
    nonce,
    user_sig: bytesToHex(ed.sign(message, key.secretKey)),
  };
}

/** `session::transcript`. */
export function transcript(
  request: SessionRequest,
  hostPk: Uint8Array,
): Uint8Array<ArrayBuffer> {
  const domain = request.stream
    ? concatBytes(
        BOUND_DOMAIN,
        Uint8Array.of(request.stream === "screen" ? 1 : 2),
      )
    : TRANSCRIPT_DOMAIN;
  return concatBytes(
    domain,
    hexToBytes(request.nonce),
    hexToBytes(request.tenant_id),
    hexToBytes(request.client_pk),
    hostPk,
  ) as Uint8Array<ArrayBuffer>;
}

/**
 * The session key, once hostd's answer checks out: `sig` must verify over
 * the transcript with `tlsSpki`, the key of the certificate the attestation
 * document binds. Throws otherwise, before any key exists.
 */
export async function agree(
  request: SessionRequest,
  response: SessionResponse,
  clientKey: ClientKey,
  tlsSpki: Uint8Array<ArrayBuffer>,
): Promise<CryptoKey> {
  const hostPk = hexToBytes(response.host_pk) as Uint8Array<ArrayBuffer>;
  const signed = transcript(request, hostPk);
  const hostKey = await crypto.subtle.importKey("spki", tlsSpki, ECDSA, false, [
    "verify",
  ]);
  const sig = hexToBytes(response.sig) as Uint8Array<ArrayBuffer>;
  const params = { name: "ECDSA", hash: "SHA-256" };
  if (!(await crypto.subtle.verify(params, hostKey, sig, signed))) {
    throw new Error("The host's session signature does not verify");
  }

  const peer = await crypto.subtle.importKey("raw", hostPk, ECDH, false, []);
  const shared = await crypto.subtle.deriveBits(
    { name: "ECDH", public: peer },
    clientKey.privateKey,
    256,
  );
  return deriveKey(new Uint8Array(shared), signed);
}

/** `SessionKey::derive`: HKDF-SHA256 of the ECDH secret over the transcript. */
export async function deriveKey(
  sharedSecret: Uint8Array<ArrayBuffer>,
  transcript: Uint8Array<ArrayBuffer>,
  extractable = false,
): Promise<CryptoKey> {
  const ikm = await crypto.subtle.importKey(
    "raw",
    sharedSecret,
    "HKDF",
    false,
    ["deriveKey"],
  );
  return crypto.subtle.deriveKey(
    { name: "HKDF", hash: "SHA-256", salt: HKDF_SALT, info: transcript },
    ikm,
    { name: "AES-GCM", length: 256 },
    extractable,
    ["encrypt", "decrypt"],
  );
}

/** `session::frame_nonce`: the direction byte, then the counter. */
export function frameNonce(
  direction: Direction,
  counter: number,
): Uint8Array<ArrayBuffer> {
  const nonce = new Uint8Array(12);
  const view = new DataView(nonce.buffer);
  view.setUint8(0, direction);
  view.setBigUint64(4, BigInt(counter));
  return nonce;
}

/** Seals the messages sent in `direction`, in order. */
export class Sealer {
  readonly #key: CryptoKey;
  readonly #direction: Direction;
  #counter = 0;

  constructor(key: CryptoKey, direction: Direction) {
    this.#key = key;
    this.#direction = direction;
  }

  /** The next message: the encrypted payload, then the 16-byte tag. */
  async seal(payload: Uint8Array<ArrayBuffer>): Promise<ArrayBuffer> {
    const iv = frameNonce(this.#direction, this.#counter++);
    return crypto.subtle.encrypt({ name: "AES-GCM", iv }, this.#key, payload);
  }
}

/**
 * Opens the messages sent in `direction`, in order. Rejects a message that
 * was forged, tampered with, dropped, reordered or replayed.
 */
export class Opener {
  readonly #key: CryptoKey;
  readonly #direction: Direction;
  #counter = 0;

  constructor(key: CryptoKey, direction: Direction) {
    this.#key = key;
    this.#direction = direction;
  }

  /** The next message's payload. */
  async open(message: Uint8Array<ArrayBuffer>): Promise<ArrayBuffer> {
    const iv = frameNonce(this.#direction, this.#counter++);
    return crypto.subtle.decrypt({ name: "AES-GCM", iv }, this.#key, message);
  }
}
