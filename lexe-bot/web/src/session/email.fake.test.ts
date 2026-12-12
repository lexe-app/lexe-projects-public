// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

// A password strong enough for the fake's check.
const PASSWORD = "violet quartz harbor ninety";

const CODE = "input[autocomplete=one-time-code]";

describe("email sign-in, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("signs up with an email and its code", { timeout: 30_000 }, async () => {
    const { target, fill, submit, shows, text } = await startApp("signed_out");
    await shows("Create your account");
    fill("input[type=email]", "new@example.com");
    fill("input[autocomplete=new-password]", PASSWORD);
    submit();
    await shows("Enter the code we sent to new@example.com.");

    fill(CODE, "1111-2222");
    submit();
    await shows("That code is wrong or has expired.");

    fill(CODE, "1234 5678");
    submit();
    await shows("Save your recovery code");
    expect(target.querySelector(".recovery dd.account")).toBeNull();
    expect(text()).not.toContain("Check your email");
  });

  it("signs in by email with its code", { timeout: 30_000 }, async () => {
    const { click, fill, submit, shows } = await startApp(
      "signed_out",
      "/sign-in",
    );
    await shows("Email or account number");
    fill("input[autocomplete=username]", "user@example.com");
    fill("input[autocomplete=current-password]", PASSWORD);
    submit();
    await shows("Enter the sign-in code we sent to user@example.com.");
    fill(CODE, "1234-5678");
    submit();
    await shows("Before you start");
    click("Agree and continue");
    await shows("New chat");
  });

  it("shows a taken address by the email field", {
    timeout: 30_000,
  }, async () => {
    const { target, fill, submit, shows } = await startApp("email_taken");
    await shows("Check your email");
    fill(CODE, "1234-5678");
    submit();
    await shows("That email signs in to another account");
    const email = target.querySelector<HTMLInputElement>("input[type=email]");
    expect(email?.getAttribute("aria-invalid")).toBe("true");
    expect(email?.value).toBe("new@example.com");
  });

  it("adds an email in Settings", { timeout: 30_000 }, async () => {
    const { target, click, fill, submit, shows, flushSync } = await startApp(
      "email_none",
      "/settings",
    );
    await shows("Account number");
    click("Add");
    fill("dialog input[type=email]", "new@example.com");
    submit();
    await shows("Enter the code we sent to new@example.com.");
    fill(`dialog ${CODE}`, "1234-5678");
    fill("dialog input[autocomplete=current-password]", PASSWORD);
    submit();
    await until(() => {
      flushSync();
      expect(target.querySelector("dialog")).toBeNull();
    });
    await shows("You sign in with it.");
    expect(target.querySelector("dd.email")?.textContent).toContain(
      "new@example.com",
    );
  });
});
