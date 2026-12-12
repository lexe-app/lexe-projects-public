// @vitest-environment happy-dom
import { type Component, flushSync } from "svelte";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { Client, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
  checkPassword: () => null,
}));

const TYPED = "a made-up password";

// The app, its session set by hand.
let App: Component;
let views: { session: SessionView | null };
let navigate: (path: string, options: { replace: boolean }) => void;
beforeAll(async () => {
  history.replaceState(null, "", "/");
  App = (await import("../App.svelte")).default;
  navigate = (await import("../lib/router.svelte")).navigate;
  const app = await import("../lib/views.svelte");
  views = app.views;
  app.connect({ subscribe() {}, dispatch() {} } as unknown as Client);
});
afterEach(() => navigate("/", { replace: true }));

function show(session: SessionView) {
  views.session = session;
  return render(App, {});
}

/** The session as the core moves it on. */
function become(session: SessionView) {
  views.session = session;
  flushSync();
}

const recovery = (email: string | null): SessionView => ({
  kind: "recovery_code",
  account: "1234 567 894",
  code: "a made-up code",
  email,
});

describe("the start screens", () => {
  it("ask for a mailed code", () => {
    const { text } = show({
      kind: "awaiting_code",
      task: "sign_up",
      email: "new@example.com",
      mail_kept: true,
      error: null,
      flow: "flow",
      invite: null,
      invite_months: 0,
      mailed_at: 0,
      password_needed: false,
    });
    expect(text()).toContain("Check your email");
    expect(text()).toContain("Enter the code we sent to new@example.com.");
  });

  it("hand the number and new password to password managers", () => {
    const { target, click, submit } = show({
      kind: "signed_out",
      error: null,
      sign_up_unfinished: false,
      keep_unlocked: true,
    });
    click("Sign up without an email");
    for (const field of target.querySelectorAll<HTMLInputElement>(
      "input[autocomplete=new-password]",
    )) {
      field.value = TYPED;
      field.dispatchEvent(new Event("input", { bubbles: true }));
    }
    submit();
    become(recovery(null));
    const form = target.querySelector(".recovery form");
    const name = form?.querySelector<HTMLInputElement>(
      "input[autocomplete=username]",
    );
    const password = form?.querySelector<HTMLInputElement>(
      "input[autocomplete=new-password]",
    );
    expect(name?.value).toBe("1234567894");
    expect(password?.value).toBe(TYPED);
  });

  it("show a recovery code with an email alone", () => {
    const { target } = show(recovery("new@example.com"));
    expect(target.textContent).toContain("Save your recovery code");
    expect(target.querySelector(".recovery dd.account")).toBeNull();
  });
});
