// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type { AccountView, Client } from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import Main from "../main/Main.svelte";
import { render } from "../test/mount.svelte";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  checkPassword: () => null,
}));

const sent: { kind: string }[] = [];
connect({
  subscribe() {},
  dispatch: (intent: { kind: string }) => sent.push(intent),
} as unknown as Client);

const account = (deletion: AccountView["deletion"] = null) =>
  ({
    number: "1234 567 894",
    email: null,
    email_refused: false,
    changing_password: false,
    deletion,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
  }) as AccountView;

/** Clicks Settings' button that deletes the account. */
function deleteAccount(target: HTMLElement) {
  target
    .querySelector<HTMLElement>("section[aria-label='Delete account'] button")
    ?.click();
  flushSync();
}

describe("deleting the account, from Settings", () => {
  it("starts at the foot of Account, apart from its cards", () => {
    const { target, text } = render(Main, {
      route: { page: "settings", section: "account" },
      account: account(),
    });
    const title = target.querySelector("#account-title");
    const last = title?.closest("section")?.lastElementChild;
    expect(last?.textContent?.trim()).toBe("Delete account");
    expect(last?.closest(".cards")).toBeNull();
    expect(text()).not.toContain("Delete your account");
    deleteAccount(target);
    expect(target.querySelector("dialog h2")?.textContent).toBe(
      "Delete your account",
    );
  });

  it("stays on another page while it works, until left", () => {
    const { target, click, set } = render(Main, {
      route: { page: "settings", section: "account" },
      account: account(),
    });
    deleteAccount(target);
    set({
      account: account({ kind: "stretching" }),
      route: { page: "routines" },
    });
    expect(target.querySelector("dialog")?.open).toBe(true);

    set({ account: account() });
    click("Cancel");
    flushSync();
    expect(target.querySelector("dialog")).toBeNull();
    expect(sent).toEqual([{ kind: "dismiss_account_deletion" }]);
  });
});
