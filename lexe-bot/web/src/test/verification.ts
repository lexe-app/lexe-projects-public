/** Verification views for tests. */

import type {
  EnclaveReportView,
  EnclavesView,
  HostCheckView,
  ProofView,
  VerificationView,
} from "../../wasm/lexe_bot_wasm.js";

/** A host this device never checked. */
export const UNCHECKED: HostCheckView = { passed: null, failed: null };

/** A view with neither host checked, as a new device's, and `change`. */
export function verificationView(
  change: Partial<VerificationView> = {},
): VerificationView {
  return {
    cloud_home: UNCHECKED,
    key_host: UNCHECKED,
    enclaves: null,
    enclaves_since: "0.0.53",
    log: null,
    computer: false,
    verify_url: "https://lexe.cloud.test/verify",
    log_url: "https://lexe.cloud.test/transparency",
    ...change,
  };
}

/** What an Azure host running a logged release proved, and `change`. */
export function proof(change: Partial<ProofView> = {}): ProofView {
  return {
    vtpm: true,
    key_host_role: false,
    desktop_wake: null,
    version: "0.4.2",
    release: {
      date: "2026-12-01",
      revision: "4f1c2a9e7b3d",
      image: "5a".repeat(32),
      link: "https://lexe.cloud.test/releases/0.4.2",
    },
    tcb: { kind: "up_to_date" },
    measurements: [
      { name: "PCR 4", value: "4c".repeat(32) },
      { name: "PCR 9", value: "9e".repeat(32) },
      { name: "PCR 11", value: "b1".repeat(32) },
    ],
    ...change,
  };
}

/**
 * The cloud home's report at `at` that its models' checker verified
 * Tinfoil's router enclave, and `change`.
 */
export function enclavesView(
  at: number,
  change: Partial<EnclavesView> = {},
): EnclavesView {
  return {
    at,
    models: { state: "verified", report: enclaveReport() },
    search: null,
    ...change,
  };
}

/** What a checker verified of Tinfoil's router enclave, and `change`. */
export function enclaveReport(
  change: Partial<EnclaveReportView> = {},
): EnclaveReportView {
  const repo = "tinfoilsh/confidential-model-router";
  return {
    host: "router-0.tinfoil.sh",
    repo,
    release: "v0.0.183",
    release_link: `https://github.com/${repo}/releases/tag/v0.0.183`,
    verified_at: new Date(2026, 11, 8, 9, 2).getTime(),
    proxy: "tinfoil-proxy 0.2.3",
    measurements: [
      { name: "Release digest", value: "93".repeat(32) },
      { name: "Enclave register", value: "e5".repeat(48) },
      { name: "HPKE key", value: "d0".repeat(32) },
    ],
    ...change,
  };
}
