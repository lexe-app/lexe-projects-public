// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

// A password strong enough for the fake's check.
const PASSWORD = "violet quartz harbor ninety";
const NEW_PASSWORD = "input[autocomplete=new-password]";
const DEAD = "This link has expired or was already used.";
const KEPT = "You keep the number, the plan and the credits.";

/** The app at the reset page, `token`'s, its new password typed. */
async function resetPage(token: string, scenario: FakeScenario = "signed_out") {
  const app = await startApp(scenario, `/reset#${token}`);
  await app.shows(KEPT);
  app.fill(NEW_PASSWORD, PASSWORD);
  return app;
}

/** Leaves the page, then opens `path` as from the mail. */
async function reopen(path: string) {
  for (const to of ["/sign-in", path]) {
    history.pushState(null, "", to);
    window.dispatchEvent(new PopStateEvent("popstate"));
    // For the page to go, before the next comes.
    await new Promise((resolve) => setTimeout(resolve));
  }
}

describe("a mailed link's page, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("clears the token from the address at once", {
    timeout: 30_000,
  }, async () => {
    const { shows } = await startApp("signed_out", "/reset?x=1#reset");
    expect(location.hash).toBe("");
    expect(location.pathname + location.search).toBe("/reset?x=1");
    await shows(KEPT);
  });

  it("resets the account, then shows its recovery code", {
    timeout: 30_000,
  }, async () => {
    const { submit, shows, text, target } = await resetPage("reset");
    expect(text()).toMatch(/Reset account \d{10} /);
    expect(text()).toMatch(/This link works until /);
    submit();
    await shows("Resetting the account.");
    await shows("Save your recovery code");
    expect(target.querySelector("input[type=checkbox]")).not.toBeNull();
  });

  it("leaves the form as it was when the reset fails", {
    timeout: 30_000,
  }, async () => {
    const { submit, shows, target } = await resetPage("reset-fails");
    submit();
    await shows("Can't reach lexe.bot. Try again.");
    const fields = target.querySelectorAll<HTMLInputElement>(NEW_PASSWORD);
    expect([...fields].map((field) => field.value)).toEqual([
      PASSWORD,
      PASSWORD,
    ]);
  });

  it("retries a lost answer with the same password", {
    timeout: 30_000,
  }, async () => {
    const { submit, shows, text } = await resetPage("reset-lost");
    submit();
    await shows("Save your recovery code");
    expect(text()).not.toContain("Can't reach lexe.bot");
  });

  it("checks the passwords match before it resets", async () => {
    const { target, submit, text, flushSync } = await resetPage("reset");
    const confirm = target.querySelectorAll<HTMLInputElement>(NEW_PASSWORD)[1];
    confirm.value = "something else";
    confirm.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    submit();
    expect(text()).toContain("The passwords don't match.");
    expect(text()).not.toContain("Resetting the account.");
  });

  it("says so where this browser has the account", {
    timeout: 30_000,
  }, async () => {
    const { shows, text } = await startApp("signed_in", "/reset#reset");
    await shows(KEPT);
    expect(text()).toContain("This browser is signed in to this account.");
  });

  it("opens the account once its new code is saved", {
    timeout: 30_000,
  }, async () => {
    const { submit, shows, target, flushSync } = await resetPage(
      "reset",
      "signed_in",
    );
    submit();
    await shows("Save your recovery code");
    target.querySelector<HTMLInputElement>("input[type=checkbox]")?.click();
    flushSync();
    submit();
    await until(() => expect(location.pathname).toBe("/"));
    await shows("New chat");
  });

  it("stops the plan's renewal", { timeout: 30_000 }, async () => {
    const { click, shows, text } = await startApp(
      "signed_out",
      "/renewal#renewal",
    );
    await shows("is paid until");
    expect(text()).toContain("Stopping the renewal deletes nothing,");
    click("Stop renewal");
    await shows("Renewal stopped");
    expect(text()).toMatch(/runs until \w+ \d+(, \d+)?, then ends\./);
    expect(text()).toContain("You can turn renewal back on after signing in.");
  });

  it("says where nothing renews, with no button", {
    timeout: 30_000,
  }, async () => {
    const { shows, target } = await startApp(
      "signed_out",
      "/renewal#no-renewal",
    );
    await shows("Nothing renews on this account.");
    expect(target.querySelector("button.wide")).toBeNull();
  });

  it("shows the page of the link's purpose, whichever address", {
    timeout: 30_000,
  }, async () => {
    const { shows } = await startApp("signed_out", "/renewal#reset");
    await shows(KEPT);
    await reopen("/reset#renewal");
    await shows("Stop the plan's renewal");
  });

  it("finds an unknown link dead", { timeout: 30_000 }, async () => {
    const { shows, click } = await startApp("signed_out", "/reset#dead");
    await shows(DEAD);
    click("Ask for a new link");
    expect(location.pathname).toBe("/recover/email");
  });

  it("takes a link pasted over a link's page", {
    timeout: 30_000,
  }, async () => {
    const { shows } = await startApp("signed_out", "/reset#dead");
    await shows(DEAD);
    // As the browser does for a new fragment alone: no reload.
    history.pushState(null, "", "/reset#renewal");
    window.dispatchEvent(new PopStateEvent("popstate"));
    window.dispatchEvent(new HashChangeEvent("hashchange"));
    await shows("Stop the plan's renewal");
    expect(location.hash).toBe("");
  });

  it("finds a used link dead", { timeout: 30_000 }, async () => {
    const { click, shows } = await startApp("signed_out", "/renewal#renewal");
    await shows("is paid until");
    click("Stop renewal");
    await shows("Renewal stopped");
    await reopen("/renewal#renewal");
    await shows(DEAD);
  });

  it("asks for the link again without its token", async () => {
    const { shows } = await startApp("signed_out", "/reset");
    await shows("Open the link from the mail again");
  });
});
