// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

// A password strong enough for the fake's check.
const PASSWORD = "violet quartz harbor ninety";

describe("the waiting list, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("is offered where sign-up needs an invite, and joined", {
    timeout: 30_000,
  }, async () => {
    const { click, fill, shows, submit, target } =
      await startApp("invite_required");
    await shows("lexe.bot is invite-only for now.");
    expect(target.querySelector("form:not([hidden])")).toBeNull();
    click("Join the waiting list");
    await shows("Confirm your address");
    fill("input[type=email]", "new@example.com");
    submit();
    await shows("Check your mail to confirm your place.");
  });

  it("isn't offered where sign-up is open", async () => {
    const { shows, text } = await startApp("signed_out");
    await shows("Create your account");
    expect(text()).not.toContain("Join the waiting list");
  });

  it("leads a join to the sign-up where it is open", async () => {
    const { fill, shows, submit } = await startApp("signed_out", "/waitlist");
    await shows("Join the waiting list");
    fill("input[type=email]", "new@example.com");
    submit();
    await shows("Sign-up is open, so there's no waiting list.");
  });

  it("signs up with an invite's link", { timeout: 30_000 }, async () => {
    const { fill, shows, submit, target } = await startApp(
      "invite_required",
      "/sign-up#lexe-friends",
    );
    await shows("Create your account");
    expect(location.hash).toBe("");
    const invite = target.querySelector<HTMLInputElement>("input.mono");
    expect(invite?.value).toBe("lexe-friends");
    fill("input[type=email]", "new@example.com");
    fill("input[autocomplete=new-password]", PASSWORD);
    submit();
    await shows("Enter the code we sent to new@example.com.");
  });

  it("confirms a place by the mail's link", async () => {
    const { shows } = await startApp(
      "invite_required",
      "/waitlist/confirm#confirm",
    );
    await shows("You're on the waiting list");
    await shows("We'll mail you an invite when there is room.");
  });

  it("says a dead link no longer works", async () => {
    const { shows } = await startApp(
      "invite_required",
      "/waitlist/confirm#old",
    );
    await shows("This link no longer works");
  });

  it("takes the address off by the mail's link", async () => {
    const { shows } = await startApp(
      "invite_required",
      "/waitlist/leave#leave",
    );
    await shows("We've taken your address off the list");
  });
});
