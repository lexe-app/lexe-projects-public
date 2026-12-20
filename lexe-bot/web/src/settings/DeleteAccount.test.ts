// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AccountView, CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import DeleteAccount from "./DeleteAccount.svelte";

const { sent, views } = vi.hoisted(() => ({
  sent: [] as unknown[],
  views: { homes: [] as unknown[], credits: null as unknown },
}));
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
  views,
}));

const TYPED = "a made-up password";

/** A plan paid until Dec 4, whose subscription at Apple stands as `apple`. */
const byApple = (apple: string) =>
  ({
    balance_micro: 0,
    balance: "0 credits",
    plan: {
      name: "lexe.bot",
      allowance: null,
      standing: {
        kind: "active",
        until: Date.UTC(2026, 11, 4, 12) / 1000,
        renews: false,
        free: false,
        breaks_at: null,
      },
      apple,
    },
    methods: { card: null, wallets: [], plan: null, top_up: null },
  }) as unknown as CreditsView;

const account = (deletion: AccountView["deletion"] = null) =>
  ({ number: "1234 567 894", deletion, model_consent: true }) as AccountView;

describe("the account's deletion", () => {
  let onclose: ReturnType<typeof vi.fn<() => void>>;
  beforeEach(() => {
    sent.length = 0;
    views.homes = [];
    views.credits = null;
    onclose = vi.fn();
  });

  /** The dialog for `account`, its field, and its two buttons. */
  function open(deletion: AccountView["deletion"] = null) {
    const shown = render(DeleteAccount, {
      account: account(deletion),
      onclose,
    });
    const dialog = shown.target.querySelector("dialog")!;
    const field = dialog.querySelector<HTMLInputElement>(
      "input[autocomplete=current-password]",
    )!;
    const type = (text: string) => {
      field.value = text;
      field.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
    };
    const remove = shown.control("Delete account") as HTMLButtonElement;
    const cancel = shown.control("Cancel") as HTMLButtonElement;
    return { ...shown, dialog, field, type, remove, cancel };
  }

  /** Presses Escape: whether the dialog let it close. */
  function pressEscape(dialog: HTMLDialogElement) {
    const event = new Event("cancel", { cancelable: true });
    dialog.dispatchEvent(event);
    return !event.defaultPrevented;
  }

  it(
    "warns while Apple renews the plan that Apple keeps charging, with " +
      "a link to cancel there",
    () => {
      views.credits = byApple("renews");
      const { lines, control } = open();
      expect(lines()).toContain(
        "Apple keeps charging for the plan until you cancel it in your App " +
          "Store subscriptions.",
      );
      const manage = control("Manage subscriptions") as HTMLAnchorElement;
      expect(manage.href).toBe("https://apps.apple.com/account/subscriptions");
      expect(manage.target).toBe("_blank");
    },
  );

  it("doesn't warn once Apple's renewal is off", () => {
    views.credits = byApple("ends");
    const { text } = open();
    expect(text()).not.toContain("Apple keeps charging");
  });

  it("says what it deletes, then asks for the password", () => {
    views.homes = [{ kind: "machine", state: { kind: "online" } }];
    views.credits = {
      balance_micro: 1,
      balance: "12,345 credits",
      plan: null,
      methods: { card: null, wallets: [], plan: null, top_up: null },
    } as unknown as CreditsView;
    const modal = vi.spyOn(HTMLDialogElement.prototype, "showModal");
    const { dialog, field, lines } = open();
    // Modal, so that nothing behind it can be used while it shows.
    expect(modal).toHaveBeenCalledOnce();
    expect(dialog.open).toBe(true);
    expect(dialog.querySelector("h2")?.textContent).toBe("Delete your account");
    expect(dialog.querySelector("h3")?.textContent).toBe("What is deleted");
    const items = [...dialog.querySelectorAll("li")].map(
      (li) => li.textContent,
    );
    expect(items).toEqual([
      "Your chats and routines, on every device.",
      "lexe.bot on your own computers stops working. The files on those " +
        "computers stay.",
      "Your balance of 12,345 credits, which isn't refunded.",
    ]);
    expect(lines()).toEqual([
      "Deleting your lexe.bot account happens now and can't be undone.",
      "Lexe keeps the record of your payments, under your account number " +
        "alone.",
    ]);
    // The account's own password, hidden, for a password manager to fill.
    expect(dialog.querySelector(`label[for="${field.id}"]`)?.textContent).toBe(
      "Password",
    );
    expect(field.type).toBe("password");
    const username = dialog.querySelector<HTMLInputElement>(
      "input[autocomplete=username]",
    );
    expect(username?.value).toBe("1234567894");
  });

  it("files the password by the email, if the account has one", () => {
    const { target } = render(DeleteAccount, {
      account: { ...account(), email: "user@example.com" },
      onclose,
    });
    const name = target.querySelector<HTMLInputElement>(
      "input[autocomplete=username]",
    );
    expect(name?.value).toBe("user@example.com");
  });

  it("deletes with the password, which leaves the field as it goes", () => {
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
    expect(sent).toEqual([{ kind: "delete_account", password: TYPED }]);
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
    const left = [{ kind: "dismiss_account_deletion" }];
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
    const { dialog, field, type, remove, cancel, text, set } = open({
      kind: "stretching",
    });
    expect(text()).toContain("Checking your password…");
    expect(field.disabled).toBe(true);
    expect(cancel.disabled).toBe(true);
    expect(remove.getAttribute("aria-disabled")).toBe("true");
    type(TYPED);
    remove.click();
    expect(pressEscape(dialog)).toBe(false);
    // A click on the backdrop is a click on the dialog itself.
    dialog.click();
    expect(dialog.open).toBe(true);

    set({ account: account({ kind: "deleting" }) });
    expect(text()).toContain("Deleting your account…");
    expect(text()).not.toContain("Checking your password…");
    expect(cancel.disabled).toBe(true);
    expect(pressEscape(dialog)).toBe(false);
    expect(sent).toEqual([]);
    expect(onclose).not.toHaveBeenCalled();
  });

  it("says why it was refused, under the field, empty and focused", () => {
    const { field, type, remove, cancel, set, target } = open();
    type(TYPED);
    remove.click();
    set({ account: account({ kind: "stretching" }) });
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
    expect(target.textContent).not.toContain("Checking your password…");
  });
});
