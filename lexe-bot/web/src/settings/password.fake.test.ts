// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

beforeEach(() => vi.resetModules());

describe("Settings' password, on the fake", () => {
  it("opens its form from Change password, and closes once changed", {
    timeout: 30_000,
  }, async () => {
    const { target, shows, fill, submit, click, flushSync } = await startApp(
      "signed_in",
      "/settings/account",
    );
    await shows("Change password");
    const card = () =>
      target.querySelector("section[aria-labelledby=password-title]")!;
    const fields = () => card().querySelectorAll("input:not([hidden])");
    expect(fields()).toHaveLength(0);

    click("Change password");
    await until(() => expect(document.activeElement).toBe(fields()[0]));
    expect(fields()).toHaveLength(3);

    // Cancel empties it.
    fill("form.password [autocomplete=current-password]", "old password");
    click("Cancel");
    expect(fields()).toHaveLength(0);
    click("Change password");
    await until(() => expect(fields()).toHaveLength(3));
    expect((fields()[0] as HTMLInputElement).value).toBe("");

    fill("form.password [autocomplete=current-password]", "old password");
    fill("form.password [autocomplete=new-password]", "a much longer one 42");
    submit();
    await until(() => {
      flushSync();
      expect(card().textContent).toContain("Password changed");
    });
    expect(fields()).toHaveLength(0);
    await until(() =>
      expect(document.activeElement?.textContent?.trim()).toBe(
        "Change password",
      ),
    );
  });
});
