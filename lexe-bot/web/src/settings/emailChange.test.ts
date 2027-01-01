// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  EmailChange,
} from "../../wasm/lexe_bot_wasm.js";
import { live } from "../lib/announce.svelte";
import { connect, views } from "../lib/views.svelte";
import { emailRow as emailSetting, openSetting } from "../test/settingsWindow";
import { turns } from "../test/turns";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  checkPassword: () => null,
}));
const confirmDialog = vi.hoisted(() =>
  vi.fn(
    async (_: { title: string; body?: string; confirmLabel: string }) => true,
  ),
);
vi.mock("../ui/confirm", () => ({ confirmDialog }));

const sent: { kind: string }[] = [];
connect({
  subscribe() {},
  dispatch: (intent: { kind: string }) => sent.push(intent),
} as unknown as Client);
afterEach(() => {
  sent.length = 0;
  live.message = "";
  confirmDialog.mockClear();
});

const account = (
  email: string | null,
  email_change: EmailChange | null = null,
  email_refused = false,
) =>
  ({
    number: "1234 567 894",
    email,
    email_refused,
    changing_password: false,
    deletion: null,
    email_change,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
  }) as AccountView;

const TYPED = "a made-up password";

const CODE_SENT: EmailChange = {
  kind: "awaiting_code",
  email: "new@example.com",
  mail_kept: true,
  error: null,
};
/** The line that names where the code went. */
const SENT_TO =
  "Enter the code we sent to new@example.com. The code works for 10 minutes.";
const BAD_CODE = {
  kind: "bad_code",
  message: "That code is wrong or has expired.",
} as const;
const TOO_MANY = {
  kind: "rate_limited",
  message: "Too many codes were sent. Try again in an hour.",
} as const;
const HINT = "Spaces, dashes and case don't matter.";
const RESENT = "A new code is on its way.";
const EMAIL_HINT =
  "An email lets you sign in with your password and a code from your inbox. " +
  "We also send security notices and, on request, a link to reset your " +
  "account and clear your chats.";

function settings(
  email: string | null,
  change: EmailChange | null = null,
  row = emailSetting,
) {
  const page = openSetting(account(email, change), row);
  /** The core's change of the email, now `change`. */
  const changeTo = (change: EmailChange | null, to = email) =>
    page.set({ account: account(to, change) });
  const dialog = () => page.target.querySelector("dialog");
  return { ...page, changeTo, dialog };
}

const submitButton = (dialog: HTMLDialogElement | null) =>
  dialog?.querySelector<HTMLButtonElement>("button[type=submit]");

/** The words of the Email detail, without its back link. */
const emailRow = (target: HTMLElement) =>
  [target.querySelector("h1"), target.querySelector(".line.email")]
    .map((part) => part?.textContent?.replace(/\s+/g, " ").trim())
    .join(" ");

const password = {
  item: { kind: "password" },
  label: "Password",
  value: null,
} as const;

describe("the account's email, in Settings", () => {
  it("explains why to add an email when there is none", () => {
    const { target } = settings(null);
    expect(emailRow(target)).toBe(`Email None Add ${EMAIL_HINT}`);
  });

  it("is the address, which the user can change or remove", () => {
    const { target } = settings("user@example.com");
    expect(emailRow(target)).toBe(
      `Email user@example.com Change Remove ${EMAIL_HINT}`,
    );
  });

  it("says when mail to it isn't getting through, until it changes", () => {
    const { target, set } = settings("user@example.com");
    set({ account: account("user@example.com", null, true) });
    expect(emailRow(target)).toBe(
      `Email user@example.com Change Remove ${EMAIL_HINT} ` +
        "Mail to this address isn't getting through. Change the address, " +
        "or notices and a reset link won't reach you.",
    );

    set({ account: account("new@example.com") });
    expect(emailRow(target)).not.toContain("isn't getting through");
  });

  it("files the password by it", () => {
    const { target, click } = settings("user@example.com", null, password);
    click("Change password");
    const name = target.querySelector<HTMLInputElement>(
      "input[autocomplete=username]",
    );
    expect(name?.value).toBe("user@example.com");
  });
});

it("keeps a failed change visible in the Password detail", () => {
  const { click, fill, submit, text } = settings(
    "user@example.com",
    null,
    password,
  );
  click("Change password");
  fill("form.password [autocomplete=current-password]", TYPED);
  fill("form.password [autocomplete=new-password]", "My next passphrase");
  fill("form.password .field:nth-of-type(3) input", "My next passphrase");
  submit();
  expect(sent).toContainEqual({
    kind: "change_password",
    current: TYPED,
    password: "My next passphrase",
  });
  views.passwordChanged = {
    error: { kind: "bad_login", message: "Wrong password" },
  };
  flushSync();
  expect(text()).toContain("Wrong password");
});

describe("adding or changing the email", () => {
  it("mails a code to the address typed", () => {
    const { target, click, fill, submit, dialog } = settings(null);
    click("Add");
    expect(dialog()?.querySelector("h2")?.textContent?.trim()).toBe(
      "Add an email",
    );
    const field = dialog()?.querySelector("input[type=email]");
    expect(document.activeElement).toBe(field);
    fill("dialog input[type=email]", " new@example.com ");
    submit();
    expect(sent).toEqual([{ kind: "set_email", email: "new@example.com" }]);
    expect(
      target.querySelector("dialog button[type=submit]")?.textContent,
    ).toContain("Send code");
  });

  it("is a change, with an email", () => {
    const { click, dialog } = settings("user@example.com");
    click("Change");
    expect(dialog()?.querySelector("h2")?.textContent?.trim()).toBe(
      "Change your email",
    );
  });

  it("stays while the code is sent, its controls off", () => {
    const { click, changeTo, dialog } = settings(null);
    click("Add");
    changeTo({ kind: "sending" });
    expect(dialog()?.querySelector<HTMLInputElement>("input")?.disabled).toBe(
      true,
    );
    const cancel = [...(dialog()?.querySelectorAll("button") ?? [])].find(
      (b) => b.textContent?.trim() === "Cancel",
    );
    expect(cancel?.disabled).toBe(true);
    const submit = dialog()?.querySelector("button[type=submit]");
    expect(submit?.getAttribute("aria-disabled")).toBe("true");
    // Escape does nothing.
    const pressEscape = new Event("cancel", { cancelable: true });
    dialog()?.dispatchEvent(pressEscape);
    expect(pressEscape.defaultPrevented).toBe(true);
  });

  it("asks for the code that went to the address, and the password", () => {
    const { click, changeTo, dialog, lines, fill, submit } = settings(null);
    click("Add");
    changeTo(CODE_SENT);
    expect(lines()).toContain(SENT_TO);
    expect(lines()).toContain("Demo: the code is 1234-5678.");
    const code = dialog()?.querySelector("input[autocomplete=one-time-code]");
    expect(document.activeElement).toBe(code);
    fill("dialog input[autocomplete=one-time-code]", "1234 5678");
    // Confirm waits for the password, filed by the account's number.
    expect(submitButton(dialog())?.disabled).toBe(true);
    submit();
    expect(sent).toEqual([]);
    const password = dialog()?.querySelector<HTMLInputElement>(
      "input[autocomplete=current-password]",
    );
    expect(password?.type).toBe("password");
    const username = dialog()?.querySelector<HTMLInputElement>(
      "input[autocomplete=username]",
    );
    expect(username?.value).toBe("1234567894");
    fill("dialog input[autocomplete=current-password]", TYPED);
    expect(submitButton(dialog())?.disabled).toBe(false);
    submit();
    expect(sent).toEqual([
      { kind: "confirm_email", code: "1234 5678", password: TYPED },
    ]);
    expect(password?.value).toBe("");
    expect(
      dialog()?.querySelector("button[type=submit]")?.textContent,
    ).toContain("Add email");

    // The address stays as the core confirms, though it names none.
    changeTo({ kind: "confirming" });
    expect(lines()).toContain(SENT_TO);
    expect(code?.hasAttribute("disabled")).toBe(true);
  });

  it("says a wrong code is wrong, by its field", () => {
    const { click, changeTo, dialog } = settings(null);
    click("Add");
    changeTo(CODE_SENT);
    // Confirm, clicked, has focus through the work.
    submitButton(dialog())?.focus();
    changeTo({ kind: "confirming" });
    changeTo({
      ...CODE_SENT,
      error: {
        kind: "bad_code",
        message: "That code is wrong or has expired.",
      },
    });
    const code = dialog()?.querySelector("input[autocomplete=one-time-code]");
    expect(code?.getAttribute("aria-invalid")).toBe("true");
    const note = code?.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(note)?.textContent).toBe(
      "That code is wrong or has expired.",
    );
    expect(document.activeElement).toBe(code);
  });

  it("mails a new code, saying so in place of the last refusal", async () => {
    const { click, changeTo, control, dialog, fill, lines, submit } =
      settings(null);
    click("Add");
    changeTo({ ...CODE_SENT, error: BAD_CODE });
    const code = dialog()?.querySelector<HTMLInputElement>(
      "input[autocomplete=one-time-code]",
    );
    const note = () => {
      const id = code?.getAttribute("aria-describedby") ?? "";
      return document.getElementById(id)?.textContent?.trim();
    };
    fill("dialog input[autocomplete=one-time-code]", "1111 2222");
    click("Send a new code");
    expect(sent).toEqual([{ kind: "resend_email_code" }]);
    expect(code?.value).toBe("");
    expect(code?.getAttribute("aria-invalid")).toBe("false");
    expect(note()).toBe(RESENT);
    await vi.waitFor(() => expect(live.message).toBe(RESENT));

    // A refusal takes the note away, as does the next code sent.
    changeTo({ ...CODE_SENT, error: TOO_MANY });
    expect(note()).toBe(HINT);
    expect(lines()).toContain(TOO_MANY.message);
    expect(live.message).toBe("");
    click("Send a new code");
    fill("dialog input[autocomplete=one-time-code]", "1234 5678");
    fill("dialog input[autocomplete=current-password]", TYPED);
    submit();
    expect(note()).toBe(HINT);

    // Off while the core takes the code.
    changeTo({ kind: "confirming" });
    expect(control("Send a new code").hasAttribute("disabled")).toBe(true);
  });

  it("says a wrong password is wrong, by its field, empty", () => {
    const { click, changeTo, dialog, fill, submit } = settings(null);
    click("Add");
    changeTo(CODE_SENT);
    fill("dialog input[autocomplete=one-time-code]", "1234 5678");
    fill("dialog input[autocomplete=current-password]", TYPED);
    submit();
    changeTo({ kind: "confirming" });
    changeTo({
      ...CODE_SENT,
      error: { kind: "bad_login", message: "Wrong password" },
    });
    const field = dialog()?.querySelector<HTMLInputElement>(
      "input[autocomplete=current-password]",
    );
    expect(field?.getAttribute("aria-invalid")).toBe("true");
    const note = field?.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(note)?.textContent).toBe("Wrong password");
    expect(field?.value).toBe("");
    expect(document.activeElement).toBe(field);
    // The code stays as typed, and isn't the one refused.
    const code = dialog()?.querySelector<HTMLInputElement>(
      "input[autocomplete=one-time-code]",
    );
    expect(code?.value).toBe("1234 5678");
    expect(code?.getAttribute("aria-invalid")).toBe("false");
    expect(dialog()?.querySelector("[role=alert]")).toBeNull();
  });

  it("says a refused address by its field, as typed", () => {
    const { click, fill, submit, changeTo, dialog } = settings(null);
    click("Add");
    fill("dialog input[type=email]", "taken@example.com");
    submit();
    changeTo({ kind: "sending" });
    changeTo(CODE_SENT);
    changeTo({ kind: "confirming" });
    changeTo({
      kind: "refused",
      error: {
        kind: "email",
        message: "Another account already uses that email",
      },
    });
    const field = dialog()?.querySelector<HTMLInputElement>("input");
    expect(field?.value).toBe("taken@example.com");
    expect(field?.getAttribute("aria-invalid")).toBe("true");
    expect(dialog()?.textContent).toContain(
      "Another account already uses that email",
    );
    expect(document.activeElement).toBe(field);
  });

  it("says any other refusal on the dialog", () => {
    const { target, click, changeTo, dialog } = settings(null);
    click("Add");
    submitButton(dialog())?.focus();
    changeTo({ kind: "sending" });
    changeTo({
      kind: "refused",
      error: { kind: "rate_limited", message: "Too many codes were sent." },
    });
    // The cursor goes back to the address, to try again.
    expect(document.activeElement).toBe(dialog()?.querySelector("input"));
    expect(dialog()?.querySelector("[role=alert]")?.textContent?.trim()).toBe(
      "Too many codes were sent.",
    );
    expect(target.querySelector(".line.email [role=alert]")).toBeNull();
  });

  it("closes once the code is taken", () => {
    const { target, click, changeTo, dialog } = settings(null);
    click("Add");
    changeTo(CODE_SENT);
    changeTo({ kind: "confirming" });
    changeTo(null, "new@example.com");
    flushSync();
    expect(dialog()).toBeNull();
    expect(emailRow(target)).toContain("new@example.com Change Remove");
  });

  it.each([
    ["an add", null],
    ["a change", "user@example.com"],
  ])("puts focus on Change once %s is done", async (_, email) => {
    const { target, click, changeTo } = settings(email);
    click(email ? "Change" : "Add");
    changeTo(CODE_SENT);
    changeTo({ kind: "confirming" });
    changeTo(null, "new@example.com");
    await turns();
    expect(document.activeElement).toBe(
      target.querySelector("[aria-label='Change email']"),
    );
  });

  it("leaves focus be for an email changed elsewhere", async () => {
    const { target, changeTo } = settings(null);
    const add = target.querySelector<HTMLElement>("[aria-label='Add email']");
    add?.focus();
    changeTo(null, "new@example.com");
    await turns();
    expect(document.activeElement).not.toBe(
      target.querySelector("[aria-label='Change email']"),
    );
  });

  it("ends the change when left", () => {
    const { click, changeTo, dialog } = settings(null);
    click("Add");
    changeTo(CODE_SENT);
    click("Cancel");
    expect(sent).toEqual([{ kind: "cancel_email_change" }]);
    changeTo(null);
    expect(dialog()).toBeNull();
  });

  it("opens on a change under way", () => {
    const { lines, dialog } = settings("user@example.com", CODE_SENT);
    expect(dialog()?.open).toBe(true);
    expect(lines()).toContain(SENT_TO);
  });
});

describe("removing the email", () => {
  it("asks for the password first", () => {
    const { click, dialog } = settings("user@example.com");
    click("Remove");
    expect(dialog()?.querySelector("h2")?.textContent).toBe(
      "Remove your email?",
    );
    expect(sent).toEqual([]);
  });

  it("puts focus on Add once removed, in place of the buttons", async () => {
    const { target, click, fill, changeTo, dialog } =
      settings("user@example.com");
    click("Remove");
    fill("dialog input[autocomplete=current-password]", TYPED);
    click("Remove email");
    expect(sent).toEqual([{ kind: "remove_email", password: TYPED }]);
    changeTo({ kind: "removing" });
    const remove = target.querySelector("[aria-label='Remove email']");
    expect(remove?.getAttribute("aria-disabled")).toBe("true");
    changeTo(null, null);
    await turns();
    expect(dialog()).toBeNull();
    expect(document.activeElement).toBe(
      target.querySelector("[aria-label='Add email']"),
    );
  });

  it("says why it was refused in its dialog alone", () => {
    const { target, click, changeTo, dialog } = settings("user@example.com");
    click("Remove");
    changeTo({ kind: "removing" });
    changeTo({
      kind: "refused",
      error: { kind: "bad_login", message: "Wrong password" },
    });
    expect(dialog()?.textContent).toContain("Wrong password");
    expect(target.querySelector(".line.email [role=alert]")).toBeNull();
  });
});

describe("signing out", () => {
  /** What the sign-out's dialog says, signed in with `email`. */
  async function signOutWords(email: string | null) {
    confirmDialog.mockResolvedValueOnce(false);
    const { click } = settings(email, null, {
      item: { kind: "sign_out" },
      label: "Sign out",
      value: null,
    });
    click("Sign out");
    await turns();
    return confirmDialog.mock.lastCall?.[0].body;
  }

  it("names the email that signs back in too", async () => {
    expect(await signOutWords("user@example.com")).toBe(
      "To sign back in, you'll need your password, and your email or " +
        "account number.",
    );
  });

  it("names only the number, without an email", async () => {
    expect(await signOutWords(null)).toBe(
      "To sign back in, you'll need your account number and password.",
    );
  });
});
