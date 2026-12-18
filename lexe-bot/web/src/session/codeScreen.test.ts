// @vitest-environment happy-dom
import type { ComponentProps } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Client, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { live } from "../lib/announce.svelte";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import SignedOut from "./SignedOut.svelte";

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
  live.message = "";
  vi.restoreAllMocks();
});

type Awaiting = Extract<SessionView, { kind: "awaiting_code" }>;
type Working = Extract<SessionView, { kind: "working" }>;
type Props = ComponentProps<typeof SignedOut>;

const BAD_CODE = {
  kind: "bad_code",
  message: "That code is wrong or has expired.",
} as const;
const awaiting = (
  task: Awaiting["task"],
  error: Awaiting["error"] = null,
): Awaiting => ({
  kind: "awaiting_code",
  task,
  email: task === "sign_up" ? "new@example.com" : "user@example.com",
  mail_kept: true,
  error,
  flow: "flow",
  invite: null,
  invite_months: 0,
  mailed_at: 0,
  password_needed: false,
});
const working = (task: Working["task"]): Working => ({
  kind: "working",
  task,
  step: "contacting",
  steps: ["contacting"],
});

/** The forms on `page`, as signed out, but for `props`. */
function start(page: "sign_up" | "sign_in", props: Partial<Props> = {}) {
  return render<Props>(SignedOut, {
    page,
    error: null,
    unfinished: false,
    working: null,
    ...props,
  });
}

/** The forms, as the session awaits a code for `task`. */
function show(task: Awaiting["task"], error: Awaiting["error"] = null) {
  return start(task, { awaiting: awaiting(task, error) });
}

const CODE = "input[autocomplete=one-time-code]";
const codeField = (target: HTMLElement) =>
  target.querySelector<HTMLInputElement>(CODE);
/** The note that describes the code field. */
const note = (target: HTMLElement) => {
  const id = codeField(target)?.getAttribute("aria-describedby") ?? "";
  return document.getElementById(id)?.textContent?.trim();
};
const HINT = "Spaces, dashes and case don't matter.";
const RESENT = "A new code is on its way.";
const TOO_MANY = {
  kind: "rate_limited",
  message: "Too many codes were sent. Try again in an hour.",
} as const;

describe("the code a sign-up mailed", () => {
  it("asks for it, in place of the form", () => {
    const { target, lines, text } = show("sign_up");
    expect(target.querySelector("h1:not([hidden] *)")?.textContent).toBe(
      "Check your email",
    );
    expect(lines()).toContain(
      "Enter the code we sent to new@example.com. The code works for 10 " +
        "minutes.",
    );
    expect(lines()).toContain("Spaces, dashes and case don't matter.");
    expect(text()).toContain("Send a new code");
    expect(text()).toContain("Use another email");
    expect(text()).not.toContain("Signing in with your account number");
    const submit = target.querySelector("form:not([hidden]) [type=submit]");
    expect(submit?.textContent?.trim()).toBe("Create account");
    expect(target.querySelector<HTMLFormElement>(".auth-form")?.hidden).toBe(
      true,
    );
  });

  it("takes the code as typed or pasted, with the cursor in it", () => {
    const { target, fill, submit } = show("sign_up");
    const field = codeField(target);
    expect(document.activeElement).toBe(field);
    expect(field?.getAttribute("inputmode")).toBe("text");
    expect(field?.getAttribute("autocapitalize")).toBe("characters");
    expect(field?.getAttribute("spellcheck")).toBe("false");
    expect(
      document.querySelector(`label[for="${field?.id}"]`)?.textContent,
    ).toBe("Code");
    fill(CODE, "1234 5678");
    submit();
    expect(sent).toEqual([
      { kind: "enter_code", code: "1234 5678", password: null },
    ]);
  });

  it("says under the field the months its invite comps", () => {
    const months = (invite_months: number) =>
      start("sign_up", {
        awaiting: { ...awaiting("sign_up"), invite_months },
      }).lines();
    expect(months(1)).toContain("This invite includes your first month free.");
    expect(months(3)).toContain(
      "This invite includes your first 3 months free.",
    );
    expect(months(0).join(" ")).not.toContain("This invite");
  });

  it("mails a new one", () => {
    const { click } = show("sign_up");
    click("Send a new code");
    expect(sent).toEqual([{ kind: "resend_code", password: null }]);
  });

  it("says a new code is on its way, clearing the field", async () => {
    const { target, click, fill, set, submit } = show("sign_up", BAD_CODE);
    fill(CODE, "1111-2222");
    click("Send a new code");
    expect(codeField(target)?.value).toBe("");
    await vi.waitFor(() => expect(live.message).toBe(RESENT));

    // In place of the last code's error, and once the core answers.
    expect(note(target)).toBe(RESENT);
    expect(codeField(target)?.getAttribute("aria-invalid")).toBe("false");
    set({ awaiting: awaiting("sign_up") });
    expect(note(target)).toBe(RESENT);

    // Read out again at the next ask, and gone at the next entry.
    click("Send a new code");
    expect(live.message).toBe("");
    await vi.waitFor(() => expect(live.message).toBe(RESENT));
    fill(CODE, "1234-5678");
    submit();
    expect(note(target)).toBe(HINT);
  });

  it("drops the note once the core refuses a new code", () => {
    const { target, click, set, lines } = show("sign_in");
    click("Send a new code");
    expect(note(target)).toBe(RESENT);
    set({ awaiting: awaiting("sign_in", TOO_MANY) });
    expect(note(target)).toBe(HINT);
    expect(lines()).toContain(TOO_MANY.message);
  });

  it("reads out each new code once, as the note shows", async () => {
    const { click, fill, set, submit } = show("sign_in");
    click("Send a new code");
    await vi.waitFor(() => expect(live.message).toBe(RESENT));

    // A refusal takes the note away, and the live region's words with it,
    // so that the next new code is read out again.
    set({ awaiting: awaiting("sign_in", TOO_MANY) });
    expect(live.message).toBe("");
    click("Send a new code");
    await vi.waitFor(() => expect(live.message).toBe(RESENT));

    // As does the next entry.
    fill(CODE, "1234-5678");
    submit();
    expect(live.message).toBe("");
  });

  it("takes back its words as it goes, said or not yet", async () => {
    const { click, set } = show("sign_in");
    click("Send a new code");
    await vi.waitFor(() => expect(live.message).toBe(RESENT));
    click("Back");
    set({ awaiting: null });
    expect(live.message).toBe("");

    // A refusal before the words are said keeps them unsaid, however
    // often they were asked for.
    set({ awaiting: awaiting("sign_in") });
    click("Send a new code");
    click("Send a new code");
    set({ awaiting: awaiting("sign_in", TOO_MANY) });
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(live.message).toBe("");
  });

  it("stays while the core takes the code, its controls off", () => {
    const { target, set, text } = show("sign_up");
    set({ awaiting: null, working: working("sign_up") });
    expect(text()).toContain("Check your email");
    expect(text()).not.toContain("Creating your account");
    expect(codeField(target)?.disabled).toBe(true);
    const submit = target.querySelector("form:not([hidden]) [type=submit]");
    expect(submit?.getAttribute("aria-disabled")).toBe("true");
    (submit as HTMLButtonElement).click();
    expect(sent).toEqual([]);
    const links = target.querySelectorAll<HTMLButtonElement>(
      ".code-form .links button",
    );
    expect([...links].map((link) => link.disabled)).toEqual([true, true]);
  });

  it("says a wrong code is wrong, by the field, which it focuses", () => {
    const { target, fill, submit, set } = show("sign_up");
    fill(CODE, "1111");
    submit();
    // The button, clicked, has focus through the work.
    target
      .querySelector<HTMLElement>("form:not([hidden]) [type=submit]")
      ?.focus();
    set({ awaiting: null, working: working("sign_up") });
    set({ awaiting: awaiting("sign_up", BAD_CODE), working: null });
    const field = codeField(target);
    expect(field?.getAttribute("aria-invalid")).toBe("true");
    expect(note(target)).toBe(BAD_CODE.message);
    // Selected, so that the next code replaces it.
    expect(document.activeElement).toBe(field);
    expect([field?.selectionStart, field?.selectionEnd]).toEqual([0, 4]);

    // Not while the next one is being taken.
    set({ awaiting: null, working: working("sign_up") });
    expect(target.textContent).not.toContain(BAD_CODE.message);
  });

  it("says any other failure on the form", () => {
    const { target } = show("sign_up", {
      kind: "network",
      message: "lexe.bot can't be reached",
    });
    const alert = target.querySelector("[role=alert]");
    expect(alert?.textContent?.trim()).toBe("lexe.bot can't be reached");
    expect(codeField(target)?.getAttribute("aria-invalid")).toBe("false");
  });

  it("goes back to the form, as typed, for another email", () => {
    const { target, click, fill, set } = start("sign_up");
    fill("input[type=email]", "typo@example.con");
    set({ awaiting: awaiting("sign_up") });
    click("Use another email");
    expect(sent).toEqual([{ kind: "cancel_code" }]);
    set({ awaiting: null });
    const email = target.querySelector<HTMLInputElement>("input[type=email]");
    expect(email?.value).toBe("typo@example.con");
    expect(document.activeElement).toBe(email);
  });

  it("shows a taken address by the sign-up's email field", () => {
    // As the page opens on the code, its address fills the form.
    const { target, fill, submit, set } = show("sign_up");
    fill(CODE, "1234-5678");
    submit();
    set({ awaiting: null, working: working("sign_up") });
    set({
      working: null,
      error: {
        kind: "email",
        message: "Another account already uses that email",
      },
    });
    const email = target.querySelector<HTMLInputElement>("input[type=email]");
    expect(email?.value).toBe("new@example.com");
    expect(email?.getAttribute("aria-invalid")).toBe("true");
    const emailNote = email?.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(emailNote)?.textContent).toBe(
      "Another account already uses that email",
    );
    expect(document.activeElement).toBe(email);
  });

  it("logs nothing of the code", () => {
    const logs = (["log", "info", "warn", "error", "debug"] as const).map(
      (level) => vi.spyOn(console, level),
    );
    const { fill, submit, set } = show("sign_up");
    fill(CODE, "1234-5678");
    submit();
    set({ awaiting: null, working: working("sign_up") });
    set({ awaiting: awaiting("sign_up", BAD_CODE), working: null });
    const said = logs.flatMap((log) => log.mock.calls.flat().map(String));
    expect(said.join(" ")).not.toContain("1234-5678");
  });
});

describe("the code a sign-in by email mailed", () => {
  it("asks for it, and says a number takes none", () => {
    const { target, lines, text } = show("sign_in");
    expect(lines()).toContain(
      "Enter the sign-in code we sent to user@example.com. The code works " +
        "for 10 minutes.",
    );
    expect(lines()).toContain(
      "Signing in with your account number takes no code.",
    );
    expect(text()).toContain("Back");
    expect(text()).not.toContain("Use another email");
    const submit = target.querySelector("form:not([hidden]) [type=submit]");
    expect(submit?.textContent?.trim()).toBe("Sign in");
  });

  it("stays through the sign-in's steps after it", () => {
    const { set, text } = show("sign_in");
    set({ awaiting: null, working: working("sign_in") });
    set({ working: { ...working("sign_in"), step: "syncing" } });
    expect(text()).toContain("Check your email");
    expect(text()).not.toContain("Loading your chats");
  });

  it("goes back to the sign-in, the address in its field", () => {
    const { target, click, set } = show("sign_in");
    click("Back");
    expect(sent).toEqual([{ kind: "cancel_code" }]);
    set({ awaiting: null });
    const name = target.querySelector<HTMLInputElement>(
      "input[autocomplete=username]",
    );
    expect(name?.value).toBe("user@example.com");
    expect(document.activeElement).toBe(name);
  });
});

describe("a code step taken up again after a reload", () => {
  const resumed = (
    task: Awaiting["task"],
    error: Awaiting["error"] = null,
  ): Awaiting => ({ ...awaiting(task, error), password_needed: true });
  const PASSWORD = "input[autocomplete=current-password]";

  it("sends the password with the code, which its field drops", () => {
    const { target, fill, submit } = start("sign_in", {
      awaiting: resumed("sign_in"),
    });
    fill(CODE, "1234-5678");
    fill(`.code-form ${PASSWORD}`, "the password");
    submit();
    expect(sent).toEqual([
      { kind: "enter_code", code: "1234-5678", password: "the password" },
    ]);
    const field = target.querySelector<HTMLInputElement>(
      `.code-form ${PASSWORD}`,
    );
    expect(field?.value).toBe("");
  });

  it("asks a sign-in's password for a new code", () => {
    const { target, click, fill, lines } = start("sign_in", {
      awaiting: resumed("sign_in"),
    });
    click("Send a new code");
    expect(sent).toEqual([]);
    expect(lines()).toContain("Enter your password to get a new code.");
    const field = target.querySelector(`.code-form ${PASSWORD}`);
    expect(field?.getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(field);

    fill(`.code-form ${PASSWORD}`, "the password");
    click("Send a new code");
    expect(sent).toEqual([{ kind: "resend_code", password: "the password" }]);
  });

  it("mails a sign-up's new code without one", () => {
    const { click } = start("sign_up", { awaiting: resumed("sign_up") });
    click("Send a new code");
    expect(sent).toEqual([{ kind: "resend_code", password: null }]);
  });

  it("shows a refused password by its field", () => {
    const { target, set } = start("sign_in", { awaiting: resumed("sign_in") });
    const refused = { kind: "bad_login", message: "Wrong email or password" };
    set({ awaiting: resumed("sign_in", refused as Awaiting["error"]) });
    const field = target.querySelector(`.code-form ${PASSWORD}`);
    expect(field?.getAttribute("aria-invalid")).toBe("true");
    const id = field?.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(id)?.textContent).toBe(refused.message);
    expect(document.activeElement).toBe(field);
    expect(target.querySelector("[role=alert]")).toBeNull();
  });
});
