// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import type {
  AccountView,
  Client,
  CreditsView,
} from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import SettingsPage from "./SettingsPage.svelte";

connect({ subscribe() {}, dispatch() {} } as unknown as Client);
afterEach(() => {
  views.credits = null;
});

const account = {
  number: "1234 567 894",
  email: "user@example.com",
  email_refused: false,
  changing_password: false,
  deletion: null,
  email_change: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as AccountView;

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

describe("Settings' Account number", () => {
  it("is the first card under Account, with the email's after it", () => {
    const { target } = render(SettingsPage, {
      section: "account",
      account,
      ondelete: () => {},
    });
    const card = target.querySelector("[aria-labelledby=number-title]")!;
    const section = card.closest("section:not(.card)");
    expect(section?.querySelector("h2")?.id).toBe("account-title");
    expect(card.previousElementSibling).toBeNull();
    const parts = (card: Element | null) => [...card!.children].map(words);
    expect(parts(card)).toEqual(["Account number", "1234567894"]);
    expect(parts(card.nextElementSibling)).toEqual([
      "Email",
      "user@example.com Change Remove You sign in with this email. " +
        "Each sign-in with the email takes a code from your inbox.",
    ]);
  });

  it("leaves the credits to the sidebar", () => {
    views.credits = {} as CreditsView;
    const { target } = render(SettingsPage, {
      section: "account",
      account,
      ondelete: () => {},
    });
    expect(target.querySelector("a[href='/credits']")).toBeNull();
  });
});
