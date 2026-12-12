import { describe, expect, it } from "vitest";
import type { KmsHostRow, KmsLogSummary } from "./api";
import { kmsHosts } from "./kms";

describe("kmsHosts", () => {
  const row = (index: number, key: string): KmsHostRow => ({
    index,
    host: { cert_key: key.repeat(130), vm: "f".repeat(64) },
    release: "0.0.55",
    recorded_at: 10 * index,
    report: key.repeat(64),
    took_over: null,
  });
  const log = (hosts: KmsHostRow[]): KmsLogSummary => ({
    checkpoint: "",
    origin: "example.com/kms-log",
    tree_size: 3,
    root_hash: "0".repeat(64),
    log_key: "0".repeat(64),
    hosts,
    read_at: 100,
  });

  it("lists hosts newest first, each since its handoff or its entry", () => {
    const first = row(0, "a");
    const second = {
      ...row(1, "b"),
      took_over: { index: 2, from: "a".repeat(130), at: 15 },
    };
    const hosts = kmsHosts(log([first, second]));
    expect(hosts.map((h) => [h.index, h.since, h.took_over_from])).toEqual([
      [1, 15, "a".repeat(130)],
      [0, 0, null],
    ]);
    expect(hosts[0].report_url).toBe(
      `https://example.com/kms-log/reports/${"b".repeat(64)}`,
    );
  });

  it("reads a log with no hosts", () => {
    expect(kmsHosts(log([]))).toEqual([]);
  });
});
