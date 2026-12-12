// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

// A password strong enough for the fake's check.
const PASSWORD = "violet quartz harbor ninety";
const CODE = "input[autocomplete=one-time-code]";
const KEY = "lexe-bot:code-step";
const MINUTE = 60_000;

/** The code step kept in this tab's `sessionStorage`, if any. */
const kept = () => {
  const json = sessionStorage.getItem(KEY);
  return json === null ? null : JSON.parse(json);
};

/** A sign-in's code step, kept as if mailed `ago` ms before. */
function keepSignIn(ago: number) {
  sessionStorage.setItem(
    KEY,
    JSON.stringify({
      task: "sign_in",
      flow: "fake-flow",
      email: "user@example.com",
      mail_kept: true,
      invite: null,
      invite_months: 0,
      mailed_at: Date.now() - ago,
    }),
  );
}

describe("a code step across a reload, on the fake", () => {
  beforeEach(() => vi.resetModules());
  afterEach(() => sessionStorage.clear());

  it("keeps a sign-up's step without its password, and takes it up", {
    timeout: 30_000,
  }, async () => {
    const first = await startApp("signed_out");
    await first.shows("Create your account");
    first.fill("input[type=email]", "new@example.com");
    first.fill("input[autocomplete=new-password]", PASSWORD);
    first.submit();
    await first.shows("Enter the code we sent to new@example.com.");
    // What `resume_code` takes, and nothing else.
    expect(Object.keys(kept()).sort()).toEqual([
      "email",
      "flow",
      "invite",
      "invite_months",
      "mail_kept",
      "mailed_at",
      "task",
    ]);
    expect(kept()).toMatchObject({ task: "sign_up", email: "new@example.com" });
    const stored = [sessionStorage, localStorage].flatMap((storage) =>
      Object.keys(storage).map((key) => storage.getItem(key)),
    );
    expect(stored.join(" ")).not.toContain(PASSWORD);

    first.unload();
    vi.resetModules();
    const { target, fill, submit, shows, text } = await startApp("signed_out");
    await shows("This page reloaded, so enter your password again too.");
    expect(text()).toContain("Enter the code we sent to new@example.com.");
    expect(
      target.querySelectorAll("form:not([hidden]) input[type=password]"),
    ).toHaveLength(2);

    // Held back until the password is in, and both fields match.
    fill(CODE, "1234-5678");
    submit();
    await shows("Enter your password.");
    fill("input[autocomplete=new-password]", PASSWORD);
    const [, confirm] = target.querySelectorAll<HTMLInputElement>(
      "input[autocomplete=new-password]",
    );
    confirm.value = "another";
    confirm.dispatchEvent(new Event("input", { bubbles: true }));
    submit();
    await shows("The passwords don't match.");
    fill("input[autocomplete=new-password]", PASSWORD);
    submit();
    await shows("Save your recovery code");
    expect(kept()).toBeNull();
  });

  it("takes up a sign-in's step, whose new code needs the password", {
    timeout: 30_000,
  }, async () => {
    keepSignIn(MINUTE);
    const { target, fill, submit, shows, click, text } = await startApp(
      "signed_out",
      "/sign-in",
    );
    await shows("Enter the sign-in code we sent to user@example.com.");
    const password = ".code-form input[autocomplete=current-password]";
    click("Send a new code");
    await shows("Enter your password to get a new code.");
    expect(text()).not.toContain("A new code is on its way.");
    expect(document.activeElement).toBe(target.querySelector(password));

    fill(password, PASSWORD);
    click("Send a new code");
    await shows("A new code is on its way.");
    // The password taken, the live step asks for the code alone.
    await until(() => expect(target.querySelector(password)).toBeNull());
    const resent = kept().mailed_at;
    expect(resent).toBeGreaterThan(Date.now() - MINUTE);
    fill(CODE, "1234-5678");
    submit();
    await shows("Before you start");
    click("Agree and continue");
    await shows("New chat");
    expect(kept()).toBeNull();
  });

  it("asks for the password again where it was wrong", {
    timeout: 30_000,
  }, async () => {
    keepSignIn(MINUTE);
    const { click, fill, submit, shows } = await startApp(
      "signed_out",
      "/sign-in",
    );
    await shows("Enter the sign-in code we sent to user@example.com.");
    fill(CODE, "1234-5678");
    fill("input[autocomplete=current-password]", "wrong password");
    submit();
    await shows("Wrong email or password");
    fill("input[autocomplete=current-password]", PASSWORD);
    submit();
    await shows("Before you start");
    click("Agree and continue");
    await shows("New chat");
  });

  it("takes up a sign-up's step kept without its invite's months", {
    timeout: 30_000,
  }, async () => {
    sessionStorage.setItem(
      KEY,
      JSON.stringify({
        task: "sign_up",
        flow: "fake-flow",
        email: "new@example.com",
        mail_kept: true,
        invite: null,
        mailed_at: Date.now() - MINUTE,
      }),
    );
    const { shows, text } = await startApp("signed_out");
    await shows("This page reloaded, so enter your password again too.");
    expect(text()).toContain("Enter the code we sent to new@example.com.");
  });

  it("forgets one given up", { timeout: 30_000 }, async () => {
    keepSignIn(MINUTE);
    const { shows, click } = await startApp("signed_out", "/sign-in");
    await shows("Enter the sign-in code we sent to user@example.com.");
    click("Back");
    await until(() => expect(kept()).toBeNull());
  });

  it("takes up none whose code has expired", async () => {
    keepSignIn(11 * MINUTE);
    const { views, text } = await startApp("signed_out", "/sign-in");
    await until(() => expect(views.session?.kind).toBe("signed_out"));
    expect(text()).not.toContain("Check your email");
    expect(kept()).toBeNull();
  });

  it("takes up none once signed in", async () => {
    keepSignIn(MINUTE);
    const { shows } = await startApp("signed_in");
    await shows("New chat");
    expect(kept()).toBeNull();
  });
});
