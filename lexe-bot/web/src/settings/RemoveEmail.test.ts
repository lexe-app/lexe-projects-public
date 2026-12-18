// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AccountView, EmailChange } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import RemoveEmail from "./RemoveEmail.svelte";

const { sent } = vi.hoisted(() => ({ sent: [] as unknown[] }));
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
}));

const TYPED = "a made-up password";

const account = (email_change: EmailChange | null = null) =>
  ({
    number: "1234 567 894",
    email: "user@example.com",
    email_change,
    file_cache: "mb100",
    model_consent: true,
  }) as AccountView;

describe("the email's removal", () => {
  let onclose: ReturnType<typeof vi.fn<() => void>>;
  beforeEach(() => {
    sent.length = 0;
    onclose = vi.fn();
  });

  /** The dialog for `account`, its field, and its two buttons. */
  function open(change: EmailChange | null = null) {
    const shown = render(RemoveEmail, { account: account(change), onclose });
    const dialog = shown.target.querySelector("dialog")!;
    const field = dialog.querySelector<HTMLInputElement>(
      "input[autocomplete=current-password]",
    )!;
    const type = (text: string) => {
      field.value = text;
      field.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
    };
    const remove = shown.control("Remove email") as HTMLButtonElement;
    const cancel = shown.control("Cancel") as HTMLButtonElement;
    return { ...shown, dialog, field, type, remove, cancel };
  }

  /** Presses Escape: whether the dialog let it close. */
  function pressEscape(dialog: HTMLDialogElement) {
    const event = new Event("cancel", { cancelable: true });
    dialog.dispatchEvent(event);
    return !event.defaultPrevented;
  }

  it("says what signs in without it, then asks for the password", () => {
    const modal = vi.spyOn(HTMLDialogElement.prototype, "showModal");
    const { dialog, field } = open();
    // Modal, so that nothing behind it can be used while it shows.
    expect(modal).toHaveBeenCalledOnce();
    expect(dialog.open).toBe(true);
    expect(dialog.querySelector("h2")?.textContent).toBe("Remove your email?");
    const lead = dialog.querySelector(
      `#${dialog.getAttribute("aria-describedby")}`,
    );
    // The number on one line.
    expect(lead?.textContent?.replace(/[ \n]+/g, " ").trim()).toBe(
      "You'll sign in with your account number, 1234\u00a0567\u00a0894, and " +
        "your password. Make sure you have the account number saved.",
    );
    // The account's own password, hidden, for a password manager to fill.
    expect(dialog.querySelector(`label[for="${field.id}"]`)?.textContent).toBe(
      "Password",
    );
    expect(field.type).toBe("password");
    const username = dialog.querySelector<HTMLInputElement>(
      "input[autocomplete=username]",
    );
    expect(username?.value).toBe("user@example.com");
  });

  it("removes it with the password, which leaves the field as it goes", () => {
    const { field, type, remove } = open();
    expect(remove.disabled).toBe(true);
    expect(remove.classList).toContain("danger");
    type(TYPED);
    expect(remove.disabled).toBe(false);

    let left: string | null = null;
    window.addEventListener("click", () => (left = field.value), {
      once: true,
    });
    remove.click();
    expect(sent).toEqual([{ kind: "remove_email", password: TYPED }]);
    expect(left).toBe("");
  });

  it("sends nothing on Enter, only on the button", () => {
    const { dialog, type } = open();
    type(TYPED);
    // Enter in a field submits its form, which goes nowhere.
    const enter = new SubmitEvent("submit", { cancelable: true });
    dialog.querySelector("form")!.dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(true);
    expect(sent).toEqual([]);
  });

  it("leaves on Cancel, Escape or a click outside", () => {
    const left = [{ kind: "cancel_email_change" }];
    const { cancel } = open();
    cancel.click();
    expect(sent).toEqual(left);
    expect(onclose).toHaveBeenCalledOnce();

    // Escape closes it, as the browser does once it isn't prevented.
    sent.length = 0;
    const escaped = open().dialog;
    expect(pressEscape(escaped)).toBe(true);
    escaped.close();
    expect(sent).toEqual(left);

    // A click on the backdrop is a click on the dialog itself.
    sent.length = 0;
    const outside = open().dialog;
    outside.click();
    expect(outside.open).toBe(false);
    expect(sent).toEqual(left);
  });

  it("can't be left while it works", () => {
    const { dialog, field, type, remove, cancel } = open({ kind: "removing" });
    expect(field.disabled).toBe(true);
    expect(cancel.disabled).toBe(true);
    expect(remove.getAttribute("aria-disabled")).toBe("true");
    type(TYPED);
    remove.click();
    expect(pressEscape(dialog)).toBe(false);
    // A click on the backdrop is a click on the dialog itself.
    dialog.click();
    expect(dialog.open).toBe(true);
    expect(sent).toEqual([]);
    expect(onclose).not.toHaveBeenCalled();
  });

  it("says why it was refused, under the field, empty and focused", () => {
    const { field, type, remove, cancel, set, target } = open();
    type(TYPED);
    remove.click();
    set({ account: account({ kind: "removing" }) });
    remove.focus();

    const error = { kind: "bad_login", message: "Wrong password" } as const;
    set({ account: account({ kind: "refused", error }) });
    const note = target.querySelector(
      `#${field.getAttribute("aria-describedby")}`,
    );
    expect(note?.textContent).toBe("Wrong password");
    expect(field.value).toBe("");
    expect(field.disabled).toBe(false);
    expect(document.activeElement).toBe(field);
    expect(cancel.disabled).toBe(false);
  });

  it("closes once the email is gone", () => {
    const { dialog, set } = open({ kind: "removing" });
    set({ account: { ...account(), email: null } });
    expect(dialog.open).toBe(false);
    expect(onclose).toHaveBeenCalledOnce();
  });
});
