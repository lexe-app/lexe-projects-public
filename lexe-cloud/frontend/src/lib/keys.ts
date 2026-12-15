/**
 * The root secret `R`, the user key derived from it, and signed requests:
 * the browser's side of `lexe_cloud_core::keys` and `::api`, which must
 * agree with them bit for bit. `keys.test.ts` pins the shared vectors.
 */

import * as ed from "@noble/ed25519";
import { hkdf } from "@noble/hashes/hkdf.js";
import { sha256, sha512 } from "@noble/hashes/sha2.js";
import {
  bytesToHex,
  concatBytes,
  hexToBytes,
  utf8ToBytes,
} from "@noble/hashes/utils.js";

// Sign synchronously: WebCrypto's SHA-512, the default, is async only.
ed.hashes.sha512 = sha512;

/** `RootSecret::HKDF_SALT`: the label, zero-padded to 32 bytes. */
const HKDF_SALT = (() => {
  const salt = new Uint8Array(32);
  salt.set(utf8ToBytes("LEXE-REALM::RootSecret"));
  return salt;
})();

/** Where this device keeps `R`, as hex. */
const STORAGE_KEY = "lexe-cloud.root-secret";

/** The key pair behind a `UserPk`. */
export interface UserKey {
  /** The ed25519 seed. */
  secretKey: Uint8Array;
  /** The account: the public key, as hex. */
  userPk: string;
}

/** `lexe_cloud_core::api::SignedRequest`. */
export interface SignedRequest {
  user_pk: string;
  /** The payload's JSON, exactly as signed. */
  payload: string;
  /** Hex. */
  sig: string;
}

/** A fresh `R`: 32 random bytes. */
export function newRootSecret(): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(32));
}

/** `R` as stored and shown: 64 lowercase hex characters. */
export function rootSecretHex(rootSecret: Uint8Array): string {
  return bytesToHex(rootSecret);
}

/** `R` from hex, ignoring whitespace. Throws if it isn't 32 bytes. */
export function parseRootSecret(hex: string): Uint8Array {
  const bytes = hexToBytes(hex.replace(/\s+/g, "").toLowerCase());
  if (bytes.length !== 32)
    throw new Error("A root secret is 64 hex characters");
  return bytes;
}

/** This device's `R`, if it has one. */
export function loadRootSecret(): Uint8Array | null {
  const hex = localStorage.getItem(STORAGE_KEY);
  return hex === null ? null : parseRootSecret(hex);
}

export function saveRootSecret(rootSecret: Uint8Array): void {
  localStorage.setItem(STORAGE_KEY, rootSecretHex(rootSecret));
}

export function forgetRootSecret(): void {
  localStorage.removeItem(STORAGE_KEY);
}

/** `RootSecret::derive_user_key_pair`. */
export function deriveUserKey(rootSecret: Uint8Array): UserKey {
  const info = utf8ToBytes("user key pair");
  const secretKey = hkdf(sha256, rootSecret, HKDF_SALT, info, 32);
  return { secretKey, userPk: bytesToHex(ed.getPublicKey(secretKey)) };
}

/**
 * `SignedRequest::sign_for`: signs `{ kind, user_pk, issued_at, ...fields,
 * site }` over the kind's domain, `site` being the name of the site the
 * request is sent to: its host, and `:port` when its address has one. The
 * field order matches the Rust side's, so the same request serializes to the
 * same bytes there.
 */
export function signRequest(
  key: UserKey,
  kind: "signup" | "auth",
  issuedAt: number,
  fields: Record<string, unknown>,
  site: string,
): SignedRequest {
  const payload = JSON.stringify({
    kind,
    user_pk: key.userPk,
    issued_at: issuedAt,
    ...fields,
    site,
  });
  const domain = utf8ToBytes(`lexe.cloud/${kind}/v1`);
  const message = concatBytes(domain, utf8ToBytes(payload));
  const sig = bytesToHex(ed.sign(message, key.secretKey));
  return { user_pk: key.userPk, payload, sig };
}
