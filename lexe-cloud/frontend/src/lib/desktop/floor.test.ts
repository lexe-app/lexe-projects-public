import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { getReport } from "../verify/api";
import { checkHost, verdict } from "../verify/checks";
import {
  type Floor,
  getAttestation,
  type RelayedAttestation,
  type TrustPolicy,
} from "./api";
import { floorKey, verifyHost, verifyKeyHost } from "./desktop";
import { LOG_POLICY } from "./policy";

const verifier = vi.hoisted(() => ({
  default: vi.fn(),
  verify: vi.fn(),
  verify_desktop_mode: vi.fn(),
  verify_desktop_wake: vi.fn(),
}));
vi.mock("../../../wasm/lexe_cloud_wasm.js", () => verifier);
vi.mock("../verify/api", () => ({ getReport: vi.fn() }));
vi.mock("./api", () => ({ getAttestation: vi.fn() }));

const wake = {
  owner: "00".repeat(32),
  container_id: "01".repeat(16),
  instance_id: "02".repeat(16),
  data_disk_id: "03".repeat(16),
};
const latest = { version: "0.2.0", tree_size: 8 };
const key = floorKey(LOG_POLICY);
const storage = { getItem: vi.fn(), setItem: vi.fn() };

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function relayed(floor: Floor): RelayedAttestation {
  return {
    doc: { admission: "wake" },
    tls_cert: "",
    collateral: null,
    policy: {
      kind: "log",
      policy: { ...LOG_POLICY, floor: { tree_size: 99, version: "9.9.9" } },
      proof: floor,
      revocations: [],
    },
    newer_release: null,
  };
}

// Stand in for the Rust verifier's two independent floor checks using
// the versions in this test. The browser must supply the latest floor.
function check(json: string): string {
  const policy: TrustPolicy = JSON.parse(json);
  if (policy.kind !== "log") throw new Error("Wrong policy");
  const { floor } = policy.policy;
  const proof = policy.proof as Floor;
  if (
    floor &&
    (proof.version < floor.version || proof.tree_size < floor.tree_size)
  ) {
    throw new Error("Rollback");
  }
  return JSON.stringify({ floor: proof, admission: "legacy" });
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.stubGlobal("localStorage", storage);
  vi.stubGlobal("navigator", {});
  let saved: string | null = null;
  storage.getItem.mockImplementation(() => saved);
  storage.setItem.mockImplementation((_, value) => {
    saved = value;
  });
  verifier.verify.mockImplementation((_, _n, _c, policy, _q, kms) => {
    expect(kms).toBe(true);
    return check(policy);
  });
  verifier.verify_desktop_wake.mockImplementation((_, _n, _c, policy) => {
    const report = check(policy);
    return { report: () => report, free: vi.fn() };
  });
  verifier.verify_desktop_mode.mockImplementation((_, _n, _c, policy) =>
    check(policy),
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("private checks of one log", () => {
  it.each([
    { version: "0.1.9", tree_size: 9 },
    { version: "0.2.0", tree_size: 7 },
  ])(
    "checks a late desktop against a key host's floor, even without Web Locks ($version, $tree_size)",
    async (old) => {
      const late = deferred<RelayedAttestation>();
      vi.mocked(getAttestation).mockReturnValue(late.promise);
      const desktop = verifyHost("token", wake);
      await verifyKeyHost(async () => relayed(latest));
      late.resolve(relayed(old));
      await expect(desktop).rejects.toThrow("Rollback");
      expect(storage.setItem).toHaveBeenCalledExactlyOnceWith(
        key,
        JSON.stringify(latest),
      );
    },
  );

  it("serializes overlapping promises in one tab without Web Locks", async () => {
    // Both responses are ready before either continuation loads WASM.
    vi.mocked(getAttestation).mockResolvedValue(relayed(latest));
    const desktop = verifyHost("token", wake);
    const kms = verifyKeyHost(async () => relayed({ ...latest, tree_size: 7 }));
    await Promise.all([
      expect(desktop).resolves.toMatchObject({ host: { floor: latest } }),
      expect(kms).rejects.toThrow("Rollback"),
    ]);
    expect(storage.setItem).toHaveBeenCalledExactlyOnceWith(
      key,
      JSON.stringify(latest),
    );
  });

  it("reads the other tab's update only after acquiring the same log lock", async () => {
    const waiting = deferred<void>();
    const release = deferred<void>();
    const request = vi.fn(async (name, check) => {
      expect(name).toBe(key);
      waiting.resolve();
      await release.promise;
      return check();
    });
    vi.stubGlobal("navigator", { locks: { request } });
    const pending = verifyKeyHost(async () =>
      relayed({ ...latest, tree_size: 7 }),
    );
    await waiting.promise;
    expect(storage.getItem).not.toHaveBeenCalled();
    storage.setItem(key, JSON.stringify(latest));
    release.resolve();
    await expect(pending).rejects.toThrow("Rollback");
    expect(storage.getItem).toHaveBeenCalledExactlyOnceWith(key);
    expect(verifier.verify).toHaveBeenCalledOnce();
    expect(storage.setItem).toHaveBeenCalledOnce();
  });

  it.each(["lock", "read", "verify", "write"])(
    "never retries a failed %s unlocked",
    async (failure) => {
      const fail = () => {
        throw new Error(failure);
      };
      const request = vi.fn(async (_key, check) =>
        failure === "lock" ? fail() : check(),
      );
      vi.stubGlobal("navigator", { locks: { request } });
      vi.mocked(getAttestation).mockResolvedValue(relayed(latest));
      if (failure === "read") storage.getItem.mockImplementation(fail);
      if (failure === "verify")
        verifier.verify_desktop_wake.mockImplementation(fail);
      if (failure === "write") storage.setItem.mockImplementation(fail);
      await expect(verifyHost("token", wake)).rejects.toThrow(failure);
      expect(request).toHaveBeenCalledExactlyOnceWith(
        key,
        expect.any(Function),
      );
      expect(storage.getItem).toHaveBeenCalledTimes(failure === "lock" ? 0 : 1);
      expect(storage.setItem).toHaveBeenCalledTimes(
        failure === "write" ? 1 : 0,
      );
    },
  );
});

it("inspects mode and the KMS role with fresh nonces and no private floor", async () => {
  const request = vi.fn();
  vi.stubGlobal("navigator", { locks: { request } });
  vi.mocked(getReport).mockResolvedValue(relayed(latest));
  const desktop = await checkHost("desktops");
  const kms = await checkHost("keys");
  if (
    desktop.state !== "checked" ||
    !desktop.result.ok ||
    kms.state !== "checked"
  ) {
    throw new Error("Expected checked reports");
  }
  expect(desktop.result.host.admission).toBe("legacy");
  expect(desktop.nonce).not.toBe(kms.nonce);
  expect(verifier.verify_desktop_mode).toHaveBeenCalledExactlyOnceWith(
    expect.any(String),
    desktop.nonce,
    expect.any(Uint8Array),
    JSON.stringify({ ...relayed(latest).policy, policy: LOG_POLICY }),
    "null",
    false,
  );
  expect(verifier.verify_desktop_wake).not.toHaveBeenCalled();
  expect(verdict(kms)).toBe("trusted");
  expect(verifier.verify).toHaveBeenCalledOnce();
  verifier.verify_desktop_mode.mockImplementation(() => {
    throw new Error("Conflicting desktop release identity");
  });
  expect(verdict(await checkHost("desktops"))).toBe("untrusted");
  expect(request).not.toHaveBeenCalled();
  expect(storage.getItem).not.toHaveBeenCalled();
  expect(storage.setItem).not.toHaveBeenCalled();
});
