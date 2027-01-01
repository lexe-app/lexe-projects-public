// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/app";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient: () => new Promise(() => {}),
}));

const KEY = "lexe-bot:send-with";

beforeEach(() => {
  vi.resetModules();
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  localStorage.clear();
});

/** The row's value in the overview, or null without the row. */
const value = () =>
  document.querySelector("#send_with .value")?.textContent?.trim() ?? null;

describe("the setting for the key that sends", () => {
  it.each([
    ["MacIntel", "Cmd+Enter"],
    ["Win32", "Ctrl+Enter"],
    ["Linux x86_64", "Ctrl+Enter"],
  ])(
    "is chosen in Settings and kept, on %s as %s",
    {
      timeout: 30_000,
    },
    async (platform, mod) => {
      vi.spyOn(navigator, "platform", "get").mockReturnValue(platform);
      const { target, shows, flushSync } = await startApp(
        "signed_in",
        "/settings",
      );
      await shows("Send with");
      expect(value()).toBe("Enter");

      document.getElementById("send_with")!.click();
      flushSync();
      const options = [...target.querySelectorAll("label.option")];
      expect(options.map((label) => label.textContent?.trim())).toEqual([
        "Enter",
        mod,
      ]);
      const [enter, modEnter] = options.map(
        (label) => label.querySelector("input")!,
      );
      expect(enter.checked).toBe(true);

      modEnter.click();
      flushSync();
      expect(modEnter.checked).toBe(true);
      expect(localStorage.getItem(KEY)).toBe("mod-enter");

      const { navigate } = await import("../lib/router.svelte");
      navigate("/settings");
      flushSync();
      expect(value()).toBe(mod);
    },
  );

  it("is absent on a touch screen", { timeout: 30_000 }, async () => {
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: query === "(pointer: coarse)",
      addEventListener() {},
      removeEventListener() {},
    }));
    const { shows } = await startApp("signed_in", "/settings");
    await shows("Appearance");
    expect(document.getElementById("send_with")).toBeNull();
  });
});
