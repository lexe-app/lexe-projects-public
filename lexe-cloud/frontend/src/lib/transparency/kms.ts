/** The KMS log's hosts, arranged for the transparency page. */

import type { Timestamp } from "../api";
import type { KmsLogSummary } from "./api";

export interface KmsHost {
  /** Its entry's position in the log. */
  index: number;
  cert_key: string;
  vm: string;
  release: string;
  /**
   * When it took over, or if the log records no handoff to it, when the log
   * recorded it.
   */
  since: Timestamp;
  /** The certificate key of the host it took over from, if logged. */
  took_over_from: string | null;
  /** Its report, the signed evidence its hardware gave, beside the log. */
  report_url: string;
}

/** The log's KMS hosts, newest first. */
export function kmsHosts(log: KmsLogSummary): KmsHost[] {
  return log.hosts
    .map(({ index, host, release, recorded_at, report, took_over }) => ({
      index,
      cert_key: host.cert_key,
      vm: host.vm,
      release,
      since: took_over?.at ?? recorded_at,
      took_over_from: took_over?.from ?? null,
      report_url: `https://${log.origin}/reports/${report}`,
    }))
    .reverse();
}
