// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  SettingsRow,
} from "../../wasm/lexe_bot_wasm.js";
import { navigate } from "../lib/router.svelte";
import { connect, views } from "../lib/views.svelte";
import Locked from "../session/Locked.svelte";
import { render } from "../test/mount.svelte";
import { settingsWithAccountRows } from "../test/settings";
import Main from "./Main.svelte";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  checkPassword: () => null,
}));
connect({ subscribe() {}, dispatch() {} } as unknown as Client);

const account = {
  number: "1234 567 894",
  email: null,
  email_refused: false,
  changing_password: false,
  deletion: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as AccountView;

/** What each shown number copies as, and each password manager's username. */
function numbers(target: HTMLElement) {
  const shown = [...target.querySelectorAll(".account-number")];
  const filed = target.querySelectorAll<HTMLInputElement>(
    "input[autocomplete=username]",
  );
  return {
    shown: shown.map((number) => number.textContent),
    filed: [...filed].map((input) => input.value),
  };
}

afterEach(() => {
  views.settings = null;
  navigate("/", { replace: true });
});

describe("an account number, signed in", () => {
  it("leaves the sidebar, Settings and the deletion bare", () => {
    const rows: SettingsRow[] = [
      {
        item: { kind: "account_number" },
        label: "Account number",
        value: account.number,
      },
      { item: { kind: "password" }, label: "Password", value: null },
      {
        item: { kind: "delete_account" },
        label: "Delete account",
        value: null,
      },
    ];
    views.settings = settingsWithAccountRows(rows);
    const { target, set } = render(Main, {
      route: { page: "chat", chat: null },
      account,
    });
    expect(numbers(target)).toEqual({ shown: ["1234567894"], filed: [] });
    navigate("/settings");
    set({ route: { page: "settings", section: null } });
    expect(numbers(target)).toEqual({ shown: ["1234567894"], filed: [] });
    target.querySelector<HTMLElement>("#delete_account")!.click();
    flushSync();
    expect(numbers(target).filed).toEqual(["1234567894"]);
    target.querySelector<HTMLDialogElement>("dialog")!.close();
    navigate("/settings?detail=password");
    flushSync();
    [...target.querySelectorAll("button")]
      .find((button) => button.textContent?.trim() === "Change password")
      ?.click();
    flushSync();
    expect(numbers(target).filed).toEqual(["1234567894"]);
  });

  it("leaves the lock screen bare", () => {
    const { target } = render(Locked, {
      account: "1234 567 894",
      error: null,
      working: null,
    });
    expect(numbers(target)).toEqual({
      shown: ["1234567894"],
      filed: ["1234567894"],
    });
  });
});
