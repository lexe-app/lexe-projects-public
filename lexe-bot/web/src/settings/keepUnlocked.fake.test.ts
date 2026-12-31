// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

beforeEach(() => {
  vi.resetModules();
});

describe("keeping this browser unlocked", () => {
  it("is switched in Settings and the unlock form follows the core", {
    timeout: 30_000,
  }, async () => {
    const { target, text, shows, click, fill, submit, flushSync } =
      await startApp("signed_in", "/settings?detail=keep_browser_unlocked");
    await shows("Keep this browser unlocked");
    expect(text()).toContain(
      "Otherwise, you enter your password each time this page loads.",
    );
    const box = () =>
      [...target.querySelectorAll("label.check")]
        .find((label) => label.textContent?.includes("Keep this browser"))
        ?.querySelector("input");
    expect(box()?.checked).toBe(true);

    // Switched off, the core's choice shows on the unlock form.
    box()?.click();
    flushSync();
    const { navigate } = await import("../lib/router.svelte");
    navigate("/settings");
    await shows("Lock");
    click("Lock");
    await shows("Unlock lexe.bot");
    expect(box()?.checked).toBe(false);

    // Ticked again with the unlock, the core keeps it on.
    box()?.click();
    fill("input[autocomplete=current-password]", "a password");
    submit();
    await shows("Settings");
    navigate("/settings?detail=keep_browser_unlocked");
    await shows("Otherwise, you enter your password");
    await until(() => {
      flushSync();
      expect(box()?.checked).toBe(true);
    });
  });
});
