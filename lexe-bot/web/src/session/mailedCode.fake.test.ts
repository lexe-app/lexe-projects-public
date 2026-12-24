// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

const KEY = "lexe-bot:mailed-code";
const CODE = "input[autocomplete=one-time-code]";
const channels: BroadcastChannel[] = [];
afterEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  for (const channel of channels.splice(0)) channel.close();
});

/** The record of `code`, as the link's page keeps it, `ago` ms old. */
const keep = (code: string, ago = 0) =>
  localStorage.setItem(KEY, JSON.stringify({ code, at: Date.now() - ago }));

/** Posts `code` as the link's page does, from another tab. */
function postCode(code: string) {
  const channel = new BroadcastChannel("lexe-bot:mailed-code");
  channels.push(channel);
  channel.postMessage({ kind: "code", id: code, code });
}

describe("a mailed code handed over, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("opens its page signed in as out, starting no client", {
    timeout: 30_000,
  }, async () => {
    makeClient.mockClear();
    const { shows } = await startApp("signed_in", "/code#abcd-2345");
    await shows("Your code");
    expect(location.hash).toBe("");
    expect(makeClient).not.toHaveBeenCalled();
  });

  it("opens the app's page signed in, starting no client", {
    timeout: 30_000,
  }, async () => {
    makeClient.mockClear();
    const { shows } = await startApp("signed_in", "/code/app#abcd-2345");
    await shows("You requested this code in the lexe.bot app. Enter it there.");
    expect(makeClient).not.toHaveBeenCalled();
  });

  it("signs in a tab that reloads into its step after the link's page", {
    timeout: 30_000,
  }, async () => {
    // The step, kept as the tab mailed its code a minute before it dropped.
    sessionStorage.setItem(
      "lexe-bot:code-step",
      JSON.stringify({
        task: "sign_in",
        flow: "fake-flow",
        email: "user@example.com",
        mail_kept: true,
        invite: null,
        invite_months: 0,
        mailed_at: Date.now() - 60_000,
      }),
    );
    keep("1234-5678");
    const { target, fill, submit, shows } = await startApp(
      "signed_out",
      "/sign-in",
    );
    await shows("This page reloaded, so enter your password again too.");
    expect(target.querySelector<HTMLInputElement>(CODE)?.value).toBe(
      "1234-5678",
    );
    expect(localStorage.getItem(KEY)).toBeNull();
    fill(".code-form input[autocomplete=current-password]", "any password");
    submit();
    await shows("New chat");
  });

  it("enters no code that the link's page got before its own was mailed", {
    timeout: 30_000,
  }, async () => {
    // As for a sign-up in the app, whose code was opened here, then typed
    // there.
    keep("1111-2222", 1000);
    const { target, shows, text } = await startApp("code_sign_in");
    await shows("Enter the sign-in code we sent to");
    await until(() => expect(localStorage.getItem(KEY)).toBeNull());
    expect(target.querySelector<HTMLInputElement>(CODE)?.value).toBe("");
    expect(text()).not.toContain("That code is wrong or has expired.");
  });

  it("is refused as a typed one, when wrong", {
    timeout: 30_000,
  }, async () => {
    const { shows } = await startApp("code_sign_in");
    await shows("Enter the sign-in code we sent to");
    postCode("1111-2222");
    await shows("That code is wrong or has expired.");
    postCode("1234-5678");
    await shows("New chat");
  });
});
