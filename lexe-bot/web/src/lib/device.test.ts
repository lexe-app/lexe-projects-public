// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const KEY = "lexe-bot:word-wrap";

beforeEach(() => localStorage.clear());
afterEach(() => localStorage.clear());

/** This device's choices, as a page that opens now reads them. */
async function opened() {
  vi.resetModules();
  return (await import("./device.svelte")).device;
}

/** Has another tab change what is stored under `key`. */
function elsewhere(key: string | null, change: () => void) {
  change();
  window.dispatchEvent(new StorageEvent("storage", { key }));
}

describe("whether a file's text wraps", () => {
  it("is off until it is chosen, and stored only while on", async () => {
    const device = await opened();
    expect(device.wordWrap).toBe(false);
    device.setWordWrap(true);
    expect(device.wordWrap).toBe(true);
    expect(localStorage.getItem(KEY)).toBe("on");
    device.setWordWrap(false);
    expect(device.wordWrap).toBe(false);
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it("is as it was stored once a page opens", async () => {
    localStorage.setItem(KEY, "on");
    expect((await opened()).wordWrap).toBe(true);
  });

  it("follows a choice made in another tab", async () => {
    const device = await opened();
    elsewhere(KEY, () => localStorage.setItem(KEY, "on"));
    expect(device.wordWrap).toBe(true);
    elsewhere(KEY, () => localStorage.removeItem(KEY));
    expect(device.wordWrap).toBe(false);

    device.setWordWrap(true);
    // All of the storage cleared, which names no key.
    elsewhere(null, () => localStorage.clear());
    expect(device.wordWrap).toBe(false);
  });
});
