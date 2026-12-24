// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type { AccountView, Client } from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import Locked from "../session/Locked.svelte";
import { render } from "../test/mount.svelte";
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

describe("an account number, signed in", () => {
  it("leaves the sidebar, Settings and the deletion bare", () => {
    const { target } = render(Main, {
      route: { page: "settings", section: "account" },
      account,
    });
    // The sidebar's, then Settings'.
    expect(numbers(target)).toEqual({
      shown: ["1234567894", "1234567894"],
      filed: [],
    });
    // The password form's, once open.
    [...target.querySelectorAll("button")]
      .find((button) => button.textContent?.trim() === "Change password")
      ?.click();
    flushSync();
    expect(numbers(target).filed).toEqual(["1234567894"]);
    // Settings' own button, which its nav's entry of that name goes to.
    target
      .querySelector<HTMLElement>("section[aria-label='Delete account'] button")
      ?.click();
    flushSync();
    expect(numbers(target).filed).toEqual(["1234567894", "1234567894"]);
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
