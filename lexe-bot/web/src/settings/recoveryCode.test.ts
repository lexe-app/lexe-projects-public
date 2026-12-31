// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  RecoveryChange,
} from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { openSetting } from "../test/settingsWindow";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  checkPassword: () => null,
}));

const sent: { kind: string }[] = [];
connect({
  subscribe() {},
  dispatch: (intent: { kind: string }) => sent.push(intent),
} as unknown as Client);
afterEach(() => {
  sent.length = 0;
});

const account = (
  recovery_change: RecoveryChange | null = null,
  no_recovery_code = false,
) =>
  ({
    number: "1234 567 894",
    email: "user@example.com",
    email_refused: false,
    changing_password: false,
    deletion: null,
    email_change: null,
    no_recovery_code,
    recovery_change,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
  }) as AccountView;

const CODE = "a made-up code";
/** A send that lexe.bot refused. */
const REFUSED = {
  kind: "rate_limited",
  message:
    "Too many attempts. Try again in a minute. The old code works until " +
    "lexe.bot saves the new code.",
} as const;
/** A send that went unanswered. */
const LOST = {
  kind: "network",
  message:
    "Can't reach lexe.bot. Try again. lexe.bot may have saved the new code " +
    "already, so keep the new code.",
} as const;

/** Settings, its account's code changing as `changeTo` says. */
function settings(noCode = false) {
  const page = openSetting(account(null, noCode), {
    item: { kind: "recovery_code" },
    label: "Recovery code",
    value: null,
  });
  const changeTo = (change: RecoveryChange | null, still = noCode) =>
    page.set({ account: account(change, still) });
  const dialog = () => page.target.querySelector("dialog");
  /** The Recovery code detail, its words, buttons and all. */
  const section = () =>
    [
      page.target.querySelector("h1"),
      page.target.querySelector(".detail .card"),
    ]
      .map((part) => part?.textContent?.replace(/\s+/g, " ").trim())
      .join(" ");
  /** Opens the dialog, and sends `password` from it. */
  const replace = (password: string) => {
    page.click(noCode ? "Make a recovery code" : "Replace recovery code");
    page.fill("dialog input[type=password]", password);
    press(button(dialog(), "Make a new code"));
  };
  return { ...page, changeTo, dialog, section, replace };
}

/** The dialog's button that `name` names. */
const button = (dialog: HTMLDialogElement | null, name: string) =>
  [...(dialog?.querySelectorAll("button") ?? [])].find(
    (b) => b.textContent?.replace(/\s+/g, " ").trim() === name,
  );

/** Clicks `control`, as a person would. */
function press(control: HTMLElement | null | undefined) {
  control?.click();
  flushSync();
}

/** Ticks the box that says the code is saved. */
const saved = (dialog: HTMLDialogElement | null) =>
  press(dialog?.querySelector<HTMLInputElement>("input[type=checkbox]"));

describe("the recovery code, in Settings", () => {
  it("says what replacing it does", () => {
    expect(settings().section()).toBe(
      "Recovery code If you lost your recovery code, or someone else may " +
        "have seen the code, replace the code. The old code then stops " +
        "working. Replace recovery code",
    );
  });

  it("says when the account has none", () => {
    expect(settings(true).section()).toBe(
      "Recovery code Your old recovery code no longer works. Make a new " +
        "code. Make a recovery code",
    );
  });
});

describe("replacing the recovery code", () => {
  it("sends the password, which empties", () => {
    const { dialog, replace } = settings();
    replace("the password");
    expect(sent).toEqual([
      { kind: "replace_recovery_code", password: "the password" },
    ]);
    const field = dialog()?.querySelector<HTMLInputElement>(
      "input[type=password]",
    );
    expect(field?.value).toBe("");
    expect(dialog()?.querySelector("h2")?.textContent?.trim()).toBe(
      "Replace your recovery code",
    );
  });

  it("checks the password, and says why it refused one", () => {
    const { dialog, replace, changeTo, text } = settings();
    replace("the wrong password");
    changeTo({ kind: "stretching" });
    expect(text()).toContain("Checking your password…");
    // Escape does nothing while it checks.
    const cancel = new Event("cancel", { cancelable: true });
    dialog()?.dispatchEvent(cancel);
    expect(cancel.defaultPrevented).toBe(true);

    changeTo({
      kind: "refused",
      error: { kind: "bad_login", message: "Wrong password" },
    });
    expect(dialog()?.textContent).toContain("Wrong password");
    expect(dialog()?.querySelector("input[type=password]")).not.toBeNull();
  });

  it("shows the new code, and sends it once it is saved", () => {
    const { dialog, replace, changeTo, text } = settings();
    replace("the password");
    changeTo({ kind: "showing", code: CODE, error: null, maybe_taken: false });
    expect(dialog()?.querySelector("h1")?.textContent).toBe(
      "Save your new recovery code",
    );
    expect(dialog()?.querySelector("dd.code")?.textContent).toBe(CODE);
    const go = button(dialog(), "Continue");
    expect(go?.disabled).toBe(true);
    saved(dialog());
    expect(go?.disabled).toBe(false);
    press(go);
    expect(sent.at(-1)).toEqual({ kind: "recovery_code_saved" });

    changeTo({ kind: "sending", code: CODE });
    expect(text()).toContain("Saving…");
    expect(button(dialog(), "Cancel")?.disabled).toBe(true);

    // lexe.bot took it.
    changeTo(null);
    expect(dialog()).toBeNull();
    expect(text()).toContain("New recovery code saved");
  });

  it("keeps the code after a refused send, to send again", () => {
    const { dialog, replace, changeTo } = settings();
    replace("the password");
    changeTo({ kind: "showing", code: CODE, error: null, maybe_taken: false });
    saved(dialog());
    press(button(dialog(), "Continue"));
    changeTo({ kind: "sending", code: CODE });
    changeTo({
      kind: "showing",
      code: CODE,
      error: REFUSED,
      maybe_taken: false,
    });

    expect(dialog()?.querySelector("[role=alert]")?.textContent?.trim()).toBe(
      REFUSED.message,
    );
    expect(dialog()?.querySelector("dd.code")?.textContent).toBe(CODE);
    sent.length = 0;
    press(button(dialog(), "Try again"));
    expect(sent).toEqual([{ kind: "recovery_code_saved" }]);
  });

  it("says lexe.bot may have the code after an unanswered send", () => {
    const { dialog, replace, changeTo, section } = settings();
    replace("the password");
    changeTo({ kind: "showing", code: CODE, error: null, maybe_taken: false });
    saved(dialog());
    press(button(dialog(), "Continue"));
    changeTo({ kind: "sending", code: CODE });
    changeTo({ kind: "showing", code: CODE, error: LOST, maybe_taken: true });

    expect(dialog()?.querySelector("[role=alert]")?.textContent?.trim()).toBe(
      LOST.message,
    );
    expect(button(dialog(), "Try again")).toBeDefined();
    expect(button(dialog(), "Cancel")).toBeUndefined();
    sent.length = 0;
    press(button(dialog(), "Close"));
    expect(sent).toEqual([{ kind: "cancel_recovery_code" }]);
    changeTo(null);
    expect(dialog()).toBeNull();
    expect(section()).toBe(
      "Recovery code lexe.bot may have saved your new recovery code. Keep " +
        "the new code, or make another code to be sure. Replace recovery code",
    );
  });

  it("drops the new code on Cancel", () => {
    const { dialog, replace, changeTo, text } = settings();
    replace("the password");
    changeTo({ kind: "showing", code: CODE, error: null, maybe_taken: false });
    sent.length = 0;
    press(button(dialog(), "Cancel"));
    expect(sent).toEqual([{ kind: "cancel_recovery_code" }]);
    changeTo(null);
    expect(dialog()).toBeNull();
    expect(text()).not.toContain("New recovery code saved");
  });

  it("makes an account's first code", () => {
    const { dialog, replace, changeTo, section } = settings(true);
    replace("the password");
    expect(dialog()?.querySelector("h2")?.textContent?.trim()).toBe(
      "Make a recovery code",
    );
    changeTo(
      { kind: "showing", code: CODE, error: null, maybe_taken: false },
      true,
    );
    saved(dialog());
    press(button(dialog(), "Continue"));
    changeTo({ kind: "sending", code: CODE }, true);
    changeTo(null, false);
    expect(section()).toBe(
      "Recovery code If you lost your recovery code, or someone else may " +
        "have seen the code, replace the code. The old code then stops " +
        "working. Replace recovery code New recovery code saved",
    );
  });
});
