/**
 * The key service's routes under `/api/v1/keys` (the backend's
 * `kms` module), which reach the key host for a sponsored
 * desktop's user. As the desktop relay, it is untrusted: the browser seals
 * what it leaves there and checks what it reads.
 */

import { request, type Timestamp } from "../api";
import type { RelayedAttestation } from "../desktop/api";

/** `lexe_cloud_core::kms::CachedKeyState`: never the secret. */
export interface DepositState {
  instance_id: string;
  data_disk_id: string;
  /** Its tenant service's name, if it has one. */
  service: string | null;
  deposited_at: Timestamp;
  /** When the key service drops it, unless the client leaves it again. */
  expires_at: Timestamp;
}

/** `ReleaseRecord`: the deposit given to a host, for one wake. */
export interface ReleaseRecord {
  at: Timestamp;
  /** The release the host proved it runs. */
  release: string;
  /** The host's VM: the SHA-256 of its vTPM's AK certificate, hex. */
  host: string;
  tenant_id: string;
}

/** `Records`: what the key service holds and did for the user. */
export interface Records {
  deposit: DepositState | null;
  /** The latest releases, oldest first. */
  releases: ReleaseRecord[];
}

/** `SealingKeyRequest`. Hex throughout. */
export interface DepositKeyRequest {
  owner: string;
  /** The nonce the browser verified the key host with. */
  nonce: string;
}

/** The key host's `SealingKeyResponse`, which the verifier checks. */
export interface DepositKeyResponse {
  deposit_pk: string;
  policy: unknown;
  sig: string;
}

/** `SealedCachedKey`: a deposit or withdrawal, sealed to the key. Hex. */
export interface SealedDeposit {
  owner: string;
  sealed: string;
}

/** The key host's `CachedKeyResponse`, which the verifier checks. */
export interface DepositResponse {
  state: string;
  sig: string;
}

/** `RecordsRequest`, signed by the user key. Hex throughout. */
export interface RecordsRequest {
  owner: string;
  nonce: string;
  user_sig: string;
}

/** The key host's `RecordsResponse`, which the verifier checks. */
export interface RecordsResponse {
  records: string;
  sig: string;
}

/** The key host's attestation document for `nonce`. */
export function getKeyHostAttestation(
  token: string,
  nonce: string,
): Promise<RelayedAttestation> {
  return request("GET", `/keys/attest?nonce=${nonce}`, { token });
}

export function postDepositKey(
  token: string,
  body: DepositKeyRequest,
): Promise<DepositKeyResponse> {
  return request("POST", "/keys/deposit/key", { body, token });
}

export function postDeposit(
  token: string,
  body: SealedDeposit,
): Promise<DepositResponse> {
  return request("POST", "/keys/deposit", { body, token });
}

/** `lexe_cloud_core::kms::KmsHostId`: a key host by its certificate
 * key and its VM. */
export interface KeyHostId {
  cert_key: string;
  vm: string;
}

/** `lexe_cloud_core::kms::HandoffLink`: that the key host `from`
 * moved all it held to `to`, as `from` signed it. */
export interface HandoffLink {
  from: string;
  to: KeyHostId;
  at: Timestamp;
  sig: string;
}

/** `lexe_cloud_core::kms::Handoffs`. */
export interface Handoffs {
  links: HandoffLink[];
}

/** The links of the handoffs that led to the key host. */
export function getHandoffs(token: string): Promise<Handoffs> {
  return request("GET", "/keys/handoffs", { token });
}

export function postRecords(
  token: string,
  body: RecordsRequest,
): Promise<RecordsResponse> {
  return request("POST", "/keys/records", { body, token });
}
