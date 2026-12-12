/**
 * "Check it yourself": what `/verify` checked, as the files
 * `lexe-cloud-attest verify` takes, and the commands that check them.
 */

import { sha256 } from "@noble/hashes/sha2.js";
import { bytesToHex } from "@noble/hashes/utils.js";
import type { DeployEnv } from "../api";
import type { RelayedAttestation } from "../desktop/api";
import { tlsCertBytes } from "../desktop/desktop";
import type { HostKind } from "./api";

/** A file to save, as `name`. */
export interface EvidenceFile {
  name: string;
  json: string;
}

/** What the page checked for a host of kind `kind`. */
export interface Evidence {
  kind: HostKind;
  /** `--nonce`: what the page asked the host to answer. */
  nonce: string;
  /** `--tls-cert`: SHA-256 of the DER certificate the host presented. */
  certSha256: string;
  /** The report, the release's proof, the revocations and the collateral. */
  files: EvidenceFile[];
}

/**
 * The evidence of the host that answered `nonce` with `relayed`, or `null`
 * for fake evidence, which proves nothing to check.
 */
export function evidence(
  kind: HostKind,
  nonce: string,
  relayed: RelayedAttestation,
): Evidence | null {
  const { policy } = relayed;
  if (policy.kind !== "log") return null;
  const file = (input: string, value: unknown) => ({
    name: `${kind}-${input}.json`,
    json: `${JSON.stringify(value, null, 2)}\n`,
  });
  return {
    kind,
    nonce,
    certSha256: bytesToHex(sha256(tlsCertBytes(relayed))),
    files: [
      file("doc", relayed.doc),
      file("proof", policy.proof),
      file("revocations", policy.revocations),
      file("collateral", relayed.collateral),
    ],
  };
}

/**
 * The log's policy for `env`'s hosts in the source: dev builds trust
 * staging's.
 */
export function policyFile(env: DeployEnv | null): string {
  return `${env === "prod" ? "prod" : "staging"}-log-policy.json`;
}

/**
 * Builds `lexe-cloud-attest` from the source at `sourceUrl` and names it
 * `$attest`, and the log's policy there for `env`'s hosts `$policy`.
 */
export function setupCommands(
  sourceUrl: string,
  env: DeployEnv | null,
): string {
  return [
    `git clone ${sourceUrl} source`,
    "cd source",
    "cargo build --release --locked -p lexe-cloud-attest",
    "attest=$PWD/target/release/lexe-cloud-attest",
    `policy=$PWD/lexe-cloud/nix/hosts/${policyFile(env)}`,
  ].join("\n");
}

/**
 * Checks `evidence`'s files, in the current directory, with `$attest` and
 * `$policy` as `setupCommands` sets them, the keys' host as a KMS host. The
 * tool fetches Intel's collateral itself.
 */
export function verifyCommand({ kind, nonce, certSha256 }: Evidence): string {
  return [
    `"$attest" verify ${kind}-doc.json`,
    `  --nonce ${nonce}`,
    `  --tls-cert ${certSha256}`,
    `  --release-proof ${kind}-proof.json`,
    `  --revocations ${kind}-revocations.json`,
    '  --log-policy "$policy"',
    ...(kind === "keys" ? ["  --kms-host"] : []),
  ].join(" \\\n");
}

/** A link's `href` that saves `file`. */
export function fileHref(file: EvidenceFile): string {
  return `data:application/json;charset=utf-8,${encodeURIComponent(file.json)}`;
}
