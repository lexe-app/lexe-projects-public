/**
 * The desktop relay under `/api/v1/relay/{instance_id}` (the backend's
 * `relay` module), which reaches the desktop's hostd for its owner. The
 * relay is untrusted: the browser verifies what it relays.
 */

import { ApiError, ErrorCode, type HostdTenantState, request } from "../api";
import type { SessionRequest, SessionResponse } from "./session";

/** `lexe_cloud_core::session::TrustPolicy`. */
export type TrustPolicy =
  | { kind: "fake" }
  | { kind: "manifest"; manifest: unknown; allow_debug: boolean }
  | {
      kind: "log";
      policy: LogPolicy;
      proof: unknown;
      revocations: unknown[];
    };

/** `lexe_cloud_core::log::LogPolicy`: a log, and the floor in it. */
export type LogPolicy = {
  /** The log's origin. */
  log_name: string;
  /** The key that signs its checkpoints, hex. */
  log_key: string;
  floor: Floor | null;
  /** How many of its witnesses must cosign a checkpoint. */
  witness_threshold?: number;
} & Record<string, unknown>;

/** `lexe_cloud_core::log::Floor`: the newest release this client accepted. */
export interface Floor {
  tree_size: number;
  version: string;
}

/** The backend's `RelayedAttestation`. */
export interface RelayedAttestation {
  /** An `AttestationDoc`, for the verifier. */
  doc: unknown;
  /** The DER certificate hostd presented to the relay, base64. */
  tls_cert: string;
  /** Intel's collateral for the TD quote; `null` under the fake policy. */
  collateral: unknown;
  policy: TrustPolicy;
  /** The release new hosts boot, if newer than the host's. Not verified. */
  newer_release: string | null;
}

/** `lexe_cloud_core::provision::ProvisionKeyRequest`. Hex throughout. */
export interface ProvisionKeyRequest {
  tenant_id: string;
  instance_id: string;
  data_disk_id: string;
  /** The nonce the browser verified the host with. */
  nonce: string;
}

/** hostd's `ProvisionKeyResponse`. Hex throughout. */
export interface ProvisionKeyResponse {
  provision_pk: string;
  /**
   * Whether provisioning would open the data disk, format a blank one, or
   * wait for one, as the host doesn't see it yet.
   */
  data_disk: "existing" | "blank" | "absent";
  /** By the attested certificate's key. */
  sig: string;
}

/** `SealedProvisionRequest`: the host secret, sealed to the key. Hex. */
export interface SealedProvisionRequest {
  tenant_id: string;
  sealed: string;
}

/** hostd's attestation document for `nonce`, and what to check it by. */
export function getAttestation(
  token: string,
  instanceId: string,
  nonce: string,
): Promise<RelayedAttestation> {
  const path = `/relay/${instanceId}/attest?nonce=${nonce}`;
  return request("GET", path, { token });
}

/** Asks hostd for a session for the desktop's tenant. */
export function postSession(
  token: string,
  instanceId: string,
  body: SessionRequest,
): Promise<SessionResponse> {
  return request("POST", `/relay/${instanceId}/session`, { body, token });
}

/** Asks hostd for a key to seal the host secret to. */
export function postProvisionKey(
  token: string,
  instanceId: string,
  body: ProvisionKeyRequest,
): Promise<ProvisionKeyResponse> {
  const path = `/relay/${instanceId}/provision/key`;
  return request("POST", path, { body, token });
}

/** Gives hostd the sealed host secret; it answers once the desktop runs. */
export async function postProvision(
  token: string,
  instanceId: string,
  body: SealedProvisionRequest,
): Promise<void> {
  await request("POST", `/relay/${instanceId}/provision`, { body, token });
}

/**
 * The state of the desktop's tenant on its host, from hostd's
 * `ContainerStatus`, or `null` if the host has none.
 */
export async function getTenant(
  token: string,
  instanceId: string,
): Promise<HostdTenantState | null> {
  try {
    return await request("GET", `/relay/${instanceId}/tenant`, { token });
  } catch (e) {
    if (e instanceof ApiError && e.code === ErrorCode.ContainerNotFound) {
      return null;
    }
    throw e;
  }
}

/** A desktop's WebSockets, each opened by a session of its own. */
export type Stream = "desktop" | "audio";

/**
 * The desktop's `stream`, which `sessionId` opens once. The page reports its
 * user's input on the screen's, which alone keeps the desktop awake.
 */
export function streamUrl(
  instanceId: string,
  stream: Stream,
  sessionId: string,
): string {
  const scheme = location.protocol === "https:" ? "wss:" : "ws:";
  const query = `session=${sessionId}&reports_input=true`;
  const path = `/api/v1/relay/${instanceId}/${stream}?${query}`;
  return `${scheme}//${location.host}${path}`;
}
