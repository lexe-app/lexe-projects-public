// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";
import { FIRST_ENTRIES } from "./history";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

describe("the credit page's history, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("shows a few entries, then the page read, then the next", {
    timeout: 30_000,
  }, async () => {
    const { views, target, click, flushSync } = await startApp(
      "signed_in",
      "/credits",
    );
    await until(() => expect(target.querySelector(".history")).not.toBeNull());
    click("Activity");
    const rows = () => target.querySelectorAll(".entry:not(.skeleton)").length;
    await until(() => {
      flushSync();
      expect(rows()).toBe(FIRST_ENTRIES);
    });
    const read = views.creditHistory!.entries.length;
    expect(read).toBeGreaterThan(FIRST_ENTRIES);

    // What was read already shows at once, reading nothing.
    click("Load more");
    await until(() => expect(rows()).toBe(read));
    expect(views.creditHistory?.loading).toBe(false);

    click("Load more");
    await until(() => {
      flushSync();
      expect(rows()).toBeGreaterThan(read);
    });
  });
});
