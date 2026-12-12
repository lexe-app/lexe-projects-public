import { describe, expect, it } from "vitest";
import type { LogPolicy, TrustPolicy } from "./api";
import { LOG_POLICY, trustPolicy } from "./policy";

const builtIn: LogPolicy = {
  allow_debug: false,
  floor: null,
  log_key: "ab".repeat(32),
  log_name: "staging.lexe.cloud/releases",
  release_key: "cd".repeat(32),
  witness_keys: [],
  witness_threshold: 0,
};
const proof = { entry: "a proof" };

function relayed(policy: LogPolicy): TrustPolicy {
  return { kind: "log", policy, proof, revocations: [] };
}

describe("the policy hosts are verified by", () => {
  it("is the built-in log's, with the relayed proofs", () => {
    const floor = { tree_size: 9, version: "9.9.9" };
    const trusted = trustPolicy(relayed({ ...builtIn, floor }), builtIn, false);
    expect(trusted).toEqual(relayed(builtIn));
  });

  it("refuses a log of other keys, witnesses or name", () => {
    const others: LogPolicy[] = [
      { ...builtIn, log_key: "ef".repeat(32) },
      { ...builtIn, release_key: "ef".repeat(32) },
      { ...builtIn, log_name: "evil.example/releases" },
      { ...builtIn, witness_threshold: 1 },
      { ...builtIn, witness_keys: [{ name: "w", key: "ef".repeat(32) }] },
      { ...builtIn, allow_debug: true },
    ];
    for (const other of others) {
      expect(() => trustPolicy(relayed(other), builtIn, false)).toThrow(
        /another release log/,
      );
    }
    const manifest: TrustPolicy = {
      kind: "manifest",
      manifest: {},
      allow_debug: false,
    };
    expect(() => trustPolicy(manifest, builtIn, false)).toThrow();
  });

  it("takes fake evidence in dev builds alone", () => {
    const fake: TrustPolicy = { kind: "fake" };
    expect(trustPolicy(fake, builtIn, true)).toEqual(fake);
    expect(() => trustPolicy(fake, builtIn, false)).toThrow(/fake/);
  });

  it("is staging's log by default", () => {
    expect(LOG_POLICY.log_name).toBe("staging.lexe.cloud/releases");
    expect(LOG_POLICY.floor).toBeNull();
  });
});
