// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

describe("the plan's renewal, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("stops, once confirmed, and resumes", { timeout: 30_000 }, async () => {
    const { shows, click, flushSync } = await startApp("signed_in", "/credits");
    await shows("Renews on");
    click("Stop renewal");
    const dialog = document.querySelector("dialog");
    expect(dialog?.textContent).toMatch(/The plan runs until .+, then ends\./);
    dialog?.querySelector<HTMLButtonElement>("button:not(.ghost)")?.click();
    flushSync();
    await shows("Ends on");
    click("Resume renewal");
    await shows("Renews on");
  });

  it("points to the checkout where nothing can resume it", {
    timeout: 30_000,
  }, async () => {
    const { shows, click } = await startApp("resume_refused", "/credits");
    await shows("Ends on");
    click("Resume renewal");
    await shows("Nothing can renew the plan now.");
  });
});
