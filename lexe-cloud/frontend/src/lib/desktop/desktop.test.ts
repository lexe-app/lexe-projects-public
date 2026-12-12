import { describe, expect, it } from "vitest";
import { floorKey } from "./desktop";

describe("the release floor", () => {
  it("is kept per log, by its origin and key", () => {
    const log = {
      log_name: "staging.lexe.cloud/releases",
      log_key: "ab".repeat(32),
      floor: null,
    };
    expect(floorKey(log)).toBe(
      `lexe-cloud.release-floor:staging.lexe.cloud/releases:${"ab".repeat(32)}`,
    );
    const floor = { tree_size: 3, version: "0.1.0" };
    expect(floorKey({ ...log, floor })).toBe(floorKey(log));

    // A new log starts with no floor.
    expect(floorKey({ ...log, log_key: "cd".repeat(32) })).not.toBe(
      floorKey(log),
    );
    expect(floorKey({ ...log, log_name: "lexe.cloud/releases" })).not.toBe(
      floorKey(log),
    );
  });
});
