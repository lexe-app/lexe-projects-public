// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import type { ErrorView, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { turns } from "../test/turns";
import { GoneNotice } from "./gone.svelte";

const signedOut = (error: ErrorView | null) =>
  ({ kind: "signed_out", error, sign_up_unfinished: false }) as SessionView;
const DELETED: ErrorView = {
  kind: "account_deleted",
  message: "Your account was deleted.",
};
const RESET: ErrorView = {
  kind: "account_reset",
  message:
    "This account was reset on Nov 24. Sign in with the account's new " +
    "password.",
};
const CHANGED: ErrorView = {
  kind: "password_changed",
  message: "Your password was changed. Sign in with the new password.",
};
const READY = { kind: "ready" } as SessionView;

const opened: { close(): void }[] = [];
/** A tab's notice, closed after the test. */
function tab() {
  const notice = new GoneNotice();
  opened.push(notice);
  return notice;
}
/** Another page of this origin on the notice's channel: what it heard. */
function otherPage() {
  const channel = new BroadcastChannel("lexe-bot:account-gone");
  opened.push(channel);
  const heard: unknown[] = [];
  channel.onmessage = ({ data }) => heard.push(data);
  return { heard, post: (data: unknown) => channel.postMessage(data) };
}
afterEach(() => {
  for (const each of opened.splice(0)) each.close();
});

describe("the notice that the account is gone", () => {
  it("goes from the tab that learns it to the others", async () => {
    const here = tab();
    const there = tab();
    const page = otherPage();
    here.follow(signedOut(DELETED));
    here.follow(signedOut({ ...DELETED }));
    expect(here.notice).toEqual(DELETED);
    await turns();
    expect(there.notice).toEqual(DELETED);
    // Once, as it changed.
    expect(page.heard).toEqual([{ notice: DELETED }]);
  });

  it("says a reset, and a password change elsewhere, too", async () => {
    const here = tab();
    const there = tab();
    here.follow(signedOut(RESET));
    await turns();
    expect(there.notice).toEqual(RESET);
    here.follow(signedOut(CHANGED));
    await turns();
    expect(there.notice).toEqual(CHANGED);
  });

  it("stays through the start screen's other sessions", async () => {
    const here = tab();
    here.follow(signedOut(DELETED));
    here.follow(signedOut({ kind: "bad_login", message: "Wrong password" }));
    here.follow({ kind: "open_elsewhere", error: null });
    here.follow({ kind: "starting" });
    expect(here.notice).toEqual(DELETED);
  });

  it("goes once an account opens again, in any tab", async () => {
    const here = tab();
    const there = tab();
    here.follow(signedOut(DELETED));
    await turns();
    there.follow(READY);
    expect(there.notice).toBeNull();
    await turns();
    expect(here.notice).toBeNull();
  });

  it("is none in a tab opened later, or for a malformed message", async () => {
    const page = otherPage();
    page.post({ notice: DELETED });
    await turns();
    const later = tab();
    expect(later.notice).toBeNull();
    const malformed = [
      DELETED,
      { notice: "This account was deleted." },
      { notice: { kind: "bad_login", message: "Wrong password" } },
      { notice: { kind: "account_reset" } },
    ];
    for (const data of malformed) page.post(data);
    await turns();
    expect(later.notice).toBeNull();
    page.post({ notice: RESET });
    await turns();
    expect(later.notice).toEqual(RESET);
  });
});
