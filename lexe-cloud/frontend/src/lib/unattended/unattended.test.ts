import { afterEach, describe, expect, it, vi } from "vitest";
import { deriveUserKey } from "../keys";
import type { ReleaseRecord } from "./api";
import { isDue, keptView, mergeReleases, moveTo, sync } from "./unattended";

function release(at: number, tenant: string): ReleaseRecord {
  return { at, release: "0.0.7", host: "ab".repeat(32), tenant_id: tenant };
}

describe("the record of releases", () => {
  it("keeps each release once, oldest first", () => {
    const kept = [release(1, "a"), release(3, "c")];
    const read = [release(3, "c"), release(2, "b"), release(4, "d")];
    expect(mergeReleases(kept, read)).toEqual([
      release(1, "a"),
      release(2, "b"),
      release(3, "c"),
      release(4, "d"),
    ]);
  });

  it("outlives the key service, which forgets on restart", () => {
    const kept = [release(1, "a"), release(2, "b")];
    expect(mergeReleases(kept, [])).toEqual(kept);
  });

  it("keeps the latest 200", () => {
    const read = Array.from({ length: 250 }, (_, i) => release(i, `${i}`));
    const merged = mergeReleases([], read);
    expect(merged).toHaveLength(200);
    expect(merged[0]).toEqual(release(50, "50"));
  });
});

describe("the pinned key host", () => {
  const a = { cert_key: "aa", vm: "1", expires_at: 100 };
  const kept = { wants: true, pin: a, earlier: [], releases: [] };

  it("stays pinned while this browser reaches it", () => {
    expect(moveTo(kept, { ...a, expires_at: 0 }, 50, false)).toEqual(kept);
  });

  it("is an earlier copy once another key host answers", () => {
    const b = { cert_key: "bb", vm: "2", expires_at: 0 };
    const moved = moveTo(kept, b, 50, false);
    expect(moved.pin).toBeNull();
    expect(moved.earlier).toEqual([a]);
    // Until it expires.
    expect(moveTo(moved, b, 100, false).earlier).toEqual([]);
  });

  it("is gone once its VM's hostd restarted, which dropped it", () => {
    const restarted = { cert_key: "cc", vm: "1", expires_at: 0 };
    const moved = moveTo(kept, restarted, 50, false);
    expect(moved.pin).toBeNull();
    expect(moved.earlier).toEqual([]);
  });

  it("moves with the deposit to the key host it was handed off to", () => {
    const b = { cert_key: "bb", vm: "2", expires_at: 0 };
    const moved = moveTo(kept, b, 50, true);
    // Until the same expiry, and with no earlier copy.
    expect(moved.pin).toEqual({ cert_key: "bb", vm: "2", expires_at: 100 });
    expect(moved.earlier).toEqual([]);
    // Then it is pinned there, and the deposit there counts as its own.
    expect(moveTo(moved, b, 55, false)).toEqual(moved);
    const held = {
      instance_id: "02",
      data_disk_id: "03",
      service: null,
      deposited_at: 20,
      expires_at: 100,
    };
    const synced = sync(moved, held, true, 55);
    expect(synced).toMatchObject({ redeposit: false, unpinned: false });
    expect(synced.kept.pin).toEqual(moved.pin);
  });

  it("with no pin, follows nothing", () => {
    const fresh = { wants: true, pin: null, earlier: [], releases: [] };
    const b = { cert_key: "bb", vm: "2", expires_at: 0 };
    expect(moveTo(fresh, b, 50, true)).toEqual(fresh);
  });

  it("is renewed once past half its life", () => {
    const deposit = {
      instance_id: "02",
      data_disk_id: "03",
      service: null,
      deposited_at: 0,
      expires_at: 100,
    };
    expect(isDue(deposit, 49)).toBe(false);
    expect(isDue(deposit, 50)).toBe(true);
  });
});

describe("what a browser does when it loads", () => {
  const held = {
    instance_id: "02",
    data_disk_id: "03",
    service: null,
    deposited_at: 0,
    expires_at: 100,
  };
  const pin = { cert_key: "aa", vm: "1", expires_at: 100 };
  const kept = { wants: true, pin, earlier: [], releases: [] };

  it("keeps its deposit, and renews it past half its life", () => {
    const synced = sync(kept, held, true, 10);
    expect(synced.redeposit).toBe(false);
    expect(synced.kept.pin).toEqual(pin);
    expect(sync(kept, held, true, 60).redeposit).toBe(true);
  });

  it("deposits again once its copy is gone", () => {
    const synced = sync(kept, null, true, 10);
    expect(synced.redeposit).toBe(true);
    expect(synced.unpinned).toBe(false);
  });

  it("stops when turned off elsewhere", () => {
    const synced = sync(kept, null, false, 10);
    expect(synced).toMatchObject({ redeposit: false, offElsewhere: true });
    expect(synced.kept.wants).toBe(false);
  });

  it("never says off with no record of a deposit made elsewhere", () => {
    // Another browser turned it on; this one has no pin, and the key host
    // it reaches signs that it holds nothing.
    const fresh = { wants: false, pin: null, earlier: [], releases: [] };
    const synced = sync(fresh, null, true, 10);
    expect(synced).toMatchObject({ redeposit: false, unpinned: true });
    expect(sync(fresh, null, false, 10).unpinned).toBe(false);
  });

  it("never replaces another client's deposit naming a service", () => {
    const fresh = { wants: true, pin: null, earlier: [], releases: [] };
    const foreign = { ...held, service: "lexe-bot" };
    expect(sync(fresh, foreign, true, 10).redeposit).toBe(false);
  });
});

describe("what the browser keeps", () => {
  const rootSecret = new Uint8Array(32).fill(7);
  const now = Math.floor(Date.now() / 1000);

  /** Stubs the browser's storage, holding `kept` for `rootSecret`'s user. */
  function keep(kept: object) {
    const owner = deriveUserKey(rootSecret).userPk;
    const key = `lexe-cloud.unattended:${owner}`;
    vi.stubGlobal("localStorage", {
      getItem: (asked: string) => (asked === key ? JSON.stringify(kept) : null),
    });
  }
  afterEach(() => vi.unstubAllGlobals());

  it("is shown without the key service, but for expired copies", () => {
    const copy = (expires_at: number) => ({
      cert_key: "aa",
      vm: null,
      expires_at,
    });
    const releases = [release(1, "a")];
    keep({
      wants: true,
      pin: null,
      earlier: [copy(now - 1), copy(now + 100)],
      releases,
    });
    expect(keptView(rootSecret)).toEqual({
      earlier: [copy(now + 100)],
      releases,
    });
  });

  it("names key hosts kept by their SPKI by their point", () => {
    const point = `04${"ab".repeat(64)}`;
    const spki = `3059301306072a8648ce3d020106082a8648ce3d030107034200${point}`;
    const old = { tls_spki: spki, vm: "1", expires_at: now + 100 };
    keep({ wants: true, pin: null, earlier: [old], releases: [] });
    expect(keptView(rootSecret).earlier).toEqual([
      { cert_key: point, vm: "1", expires_at: now + 100 },
    ]);
  });
});
