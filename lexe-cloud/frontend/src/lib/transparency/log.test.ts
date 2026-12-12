import { describe, expect, it } from "vitest";
import type { ImageRelease, LogEntry } from "./api";
import { arrange, builderBound, precedes } from "./log";

describe("arrange", () => {
  const image = (id: string): ImageRelease => ({
    image_id: id.repeat(64),
    revision: "dirty",
    release_date: "2026-11-07",
    release_url: "",
    debug: false,
  });
  const release = (version: string, id: string): LogEntry => ({
    published_at: 1,
    event: { release: { version, image: image(id) } },
  });
  const revocation = (id: string): LogEntry => ({
    published_at: 2,
    event: { revocation: { image_id: id.repeat(64), reason: "Bad" } },
  });

  it("lists releases newest first, with their revocations", () => {
    const entries = [
      release("0.1.0", "a"),
      release("0.2.0", "b"),
      revocation("a"),
      revocation("c"),
    ];
    const { releases, revocations } = arrange(entries);
    expect(releases.map((r) => [r.index, r.version, r.revoked])).toEqual([
      [1, "0.2.0", null],
      [0, "0.1.0", "Bad"],
    ]);
    // An image the log never released stays without a version.
    expect(revocations.map((r) => [r.index, r.version])).toEqual([
      [2, "0.1.0"],
      [3, null],
    ]);
  });

  it("reads an empty log", () => {
    expect(arrange([])).toEqual({ releases: [], revocations: [] });
  });
});

describe("precedes", () => {
  it("compares versions by their numbers, not their text", () => {
    expect(precedes("0.0.9", "0.0.35")).toBe(true);
    expect(precedes("0.0.34", "0.0.35")).toBe(true);
    expect(precedes("0.0.35", "0.0.35")).toBe(false);
    expect(precedes("0.0.36", "0.0.35")).toBe(false);
    expect(precedes("0.1.0", "0.0.35")).toBe(false);
    expect(precedes("0.9.99", "1.0.0")).toBe(true);
  });

  it("puts staging's dated trials before their release", () => {
    const order = [
      "0.1.0",
      "0.1.1-20261211",
      "0.1.1-20261211.2",
      "0.1.1-20261211.10",
      "0.1.1-20261212",
      "0.1.1",
    ];
    for (const [i, a] of order.entries()) {
      for (const [j, b] of order.entries()) {
        expect(precedes(a, b)).toBe(i < j);
      }
    }
  });

  it("orders other pre-releases as semver does", () => {
    expect(precedes("0.0.35-rc.1", "0.0.35")).toBe(true);
    expect(precedes("1.0.0-alpha", "1.0.0-alpha.1")).toBe(true);
    expect(precedes("1.0.0-alpha.1", "1.0.0-alpha.beta")).toBe(true);
    expect(precedes("1.0.0-alpha.beta", "1.0.0-beta")).toBe(true);
    expect(precedes("1.0.0-beta", "1.0.0-alpha")).toBe(false);
  });

  it("ignores build metadata", () => {
    expect(precedes("0.0.34+build", "0.0.35")).toBe(true);
    expect(precedes("0.0.35+build", "0.0.35")).toBe(false);
    expect(precedes("0.0.35-rc.1+build", "0.0.35")).toBe(true);
  });
});

describe("builderBound", () => {
  it("holds of the releases before 0.0.35", () => {
    expect(builderBound("0.0.34")).toBe(true);
    expect(builderBound("0.0.35")).toBe(false);
  });
});
