// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

describe("the step before an account's first use, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("isn't asked again through a lock and an unlock", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, fill, submit, shows, text, views } =
      await startApp("signed_in");
    await shows("New chat");
    expect(text()).not.toContain("Before you start");

    dispatch({ kind: "lock" });
    await shows("Unlock lexe.bot");
    fill("input[autocomplete=current-password]", "any password");
    submit();
    await shows("New chat");
    expect(text()).not.toContain("Before you start");
    const session = views.session;
    expect(session?.kind === "ready" && session.account.model_consent).toBe(
      true,
    );
  });
});
