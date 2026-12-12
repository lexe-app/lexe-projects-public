/**
 * The release log under `/api/v1/transparency`, and the KMS log under
 * `/api/v1/transparency/kms-log`, for everyone. The types mirror the
 * transparency section of `lexe_cloud_core::api` and the log entries of
 * `lexe_cloud_core::log`; keys and hashes are hex.
 */

import { request, type Timestamp } from "../api";

/** `lexe_cloud_core::measure::AzureCvmMeasurements`: vTPM PCRs. */
export interface AzureCvmMeasurements {
  pcr4: string;
  pcr9: string;
  pcr11: string;
}

/** `lexe_cloud_core::measure::TdxMeasurements`. */
export interface TdxMeasurements {
  mrtd: string;
  rtmr0: string;
  rtmr1: string;
  rtmr2: string;
  rtmr3: string;
}

/** `lexe_cloud_core::release::ImageRelease`. */
export interface ImageRelease {
  /** SHA-256 of the UKI every platform boots. */
  image_id: string;
  /** The commit it was built from; `dirty` if not from a clean checkout. */
  revision: string;
  release_date: string;
  release_url: string;
  debug: boolean;
  azure_cvm?: AzureCvmMeasurements;
  tdx?: TdxMeasurements;
}

/** `lexe_cloud_core::log::LogEntry`. */
export interface LogEntry {
  published_at: Timestamp;
  event:
    | { release: { version: string; image: ImageRelease } }
    | { revocation: { image_id: string; reason: string } };
}

export interface LogWitness {
  name: string;
  key: string;
  /** When it cosigned the checkpoint; `null` if it hasn't. */
  cosigned_at: Timestamp | null;
}

export interface TransparencyLog {
  /** The checkpoint note, signatures included. */
  checkpoint: string;
  origin: string;
  tree_size: number;
  root_hash: string;
  log_key: string;
  release_key: string;
  witness_threshold: number;
  witnesses: LogWitness[];
  /** Oldest first: an entry's index is its position. */
  entries: LogEntry[];
  read_at: Timestamp;
}

/** The release log, as the backend verified it. 404 before it's published. */
export function getTransparencyLog(): Promise<TransparencyLog> {
  return request("GET", "/transparency");
}

/** `lexe_cloud_core::kms::KmsHostId`. */
export interface KmsHostId {
  /** hostd's certificate key, new at every start. */
  cert_key: string;
  /** The SHA-256 of its VM's AK certificate. */
  vm: string;
}

/** `lexe_cloud_core::api::KmsTakeover`: a handoff to a KMS host. */
export interface KmsTakeover {
  index: number;
  /** The old host's certificate key. */
  from: string;
  /** When the old host handed off. */
  at: Timestamp;
}

/** `lexe_cloud_core::api::KmsHostRow`. */
export interface KmsHostRow {
  index: number;
  host: KmsHostId;
  release: string;
  recorded_at: Timestamp;
  /** The SHA-256 of its report, served at `reports/<report>` in the log. */
  report: string;
  took_over: KmsTakeover | null;
}

/** `lexe_cloud_core::api::KmsLogSummary`. */
export interface KmsLogSummary {
  /** The checkpoint note, its signature included. */
  checkpoint: string;
  origin: string;
  tree_size: number;
  root_hash: string;
  log_key: string;
  /** Oldest first. */
  hosts: KmsHostRow[];
  read_at: Timestamp;
}

/**
 * The KMS log, as the backend verified it. 404 where none is kept, and before
 * the first entry.
 */
export function getKmsLog(): Promise<KmsLogSummary> {
  return request("GET", "/transparency/kms-log");
}
