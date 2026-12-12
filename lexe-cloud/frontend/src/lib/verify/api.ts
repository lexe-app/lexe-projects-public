/**
 * `/verify`'s route, `POST /api/v1/verify/attest`, for anyone: a running
 * host's report for a nonce of the caller's, as the relay serves a
 * desktop's owner. The control plane picks the host and names it nowhere.
 */

import { request } from "../api";
import type { RelayedAttestation } from "../desktop/api";

/** Each kind of host there is to check. */
export const HOST_KINDS = ["desktops", "keys"] as const;

/**
 * Which host to check: the one a new desktop wakes on, or else another that
 * runs desktops, or the key service's.
 */
export type HostKind = (typeof HOST_KINDS)[number];

/** The report of a host of kind `host` for `nonce`, hex. */
export function getReport(
  host: HostKind,
  nonce: string,
): Promise<RelayedAttestation> {
  return request("POST", "/verify/attest", { body: { nonce, host } });
}
