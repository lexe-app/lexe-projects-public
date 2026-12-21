// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type {
  AccountView,
  Client,
  HomeView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import { verificationView } from "../test/verification";
import SettingsPage from "./SettingsPage.svelte";

connect({ subscribe() {}, dispatch() {} } as unknown as Client);
afterEach(() => {
  views.settings = null;
  views.homes = [];
});

const account = {
  number: "1234 567 894",
  email: null,
  email_refused: false,
  changing_password: false,
  deletion: null,
  email_change: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as AccountView;

const settings = {
  model: null,
  model_fixed: false,
  new_chat_model: null,
  mode: "ask",
  send: {
    mode: "ask",
    label: "",
    detail: "",
    confirm: { title: "", body: "", action: "" },
  },
  memory: true,
  about: {
    name: null,
    max_name_chars: 60,
    tz: null,
    name_changed: null,
    tz_changed: null,
  },
  deposit: { kind: "not_kept", reason: { kind: "never_opened" } },
  earlier_deposits: [],
  verification: verificationView(),
} as SettingsView;

const home = (id: string, name: string): HomeView => ({
  id,
  name,
  kind: "machine",
  state: { kind: "asleep" },
  selected: false,
  disk: null,
  deletion: null,
  sandbox: null,
  update: null,
  files_gone_before: null,
  connections: [],
  connectors: [],
  connect: { can: null, flow: null, listed: null },
  files: {
    folder: null,
    file: null,
    changes_files: false,
    has_trash: false,
    trash: null,
  },
  memory: { text: "", max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
});

/**
 * Settings, and its nav: each entry's words, indented under Sign-in and
 * Homes.
 */
function page() {
  const shown = render(SettingsPage, { account, ondelete: () => {} });
  const nav = () =>
    shown.target.querySelector<HTMLElement>(
      "nav[aria-label='Settings sections']",
    )!;
  const entries = () =>
    [...nav().querySelectorAll("button")].map((button) => {
      const words = button.textContent?.trim();
      return button.closest("ul ul") ? `  ${words}` : words;
    });
  const entry = (name: string) =>
    [...nav().querySelectorAll("button")].find(
      (button) => button.textContent?.trim() === name,
    )!;
  const current = () =>
    nav().querySelector("[aria-current=location]")?.textContent?.trim();
  return { ...shown, nav, entries, entry, current };
}

describe("Settings' nav", () => {
  it("lists the sections, Sign-in's cards under it, and About you, Agent and Verification once they come", () => {
    views.homes = [home("cloud", "Cloud")];
    const { entries } = page();
    expect(entries()).toEqual([
      "Sign-in",
      "  Account number",
      "  Password",
      "  Recovery code",
      "Homes",
      "  Cloud",
      "This device",
      "Delete account",
    ]);

    views.settings = settings;
    flushSync();
    expect(entries()).toEqual([
      "Sign-in",
      "  Account number",
      "  Password",
      "  Recovery code",
      "About you",
      "Agent",
      "Homes",
      "  Cloud",
      "Verification",
      "This device",
      "Delete account",
    ]);
  });

  it("follows the homes as they come, change their names, and go", () => {
    views.homes = [home("cloud", "Cloud")];
    const { entries } = page();
    const homes = () =>
      entries()
        .slice(entries().indexOf("Homes"))
        .filter((e) => e?.startsWith("  "));

    views.homes = [home("cloud", "Cloud"), home("laptop", "Work laptop")];
    flushSync();
    expect(homes()).toEqual(["  Cloud", "  Work laptop"]);

    views.homes = [home("cloud", "Cloud"), home("laptop", "Desk")];
    flushSync();
    expect(homes()).toEqual(["  Cloud", "  Desk"]);

    views.homes = [home("laptop", "Desk")];
    flushSync();
    expect(homes()).toEqual(["  Desk"]);
  });

  it("goes to a section's heading or a card's, marked, with the address as it was", () => {
    views.settings = settings;
    views.homes = [home("cloud", "Cloud")];
    const { entry, current } = page();
    const address = location.href;
    const visits = history.length;

    entry("Sign-in").click();
    flushSync();
    expect(document.activeElement?.id).toBe("sign-in-title");
    expect(current()).toBe("Sign-in");
    expect([location.href, history.length]).toEqual([address, visits]);

    entry("Password").click();
    flushSync();
    expect(document.activeElement?.tagName).toBe("H3");
    expect(document.activeElement?.id).toBe("password-title");
    expect(current()).toBe("Password");

    entry("Verification").click();
    flushSync();
    expect(document.activeElement?.textContent).toBe("Verification");
    expect(current()).toBe("Verification");
  });

  it("goes to a home's name, and to the section without a heading", () => {
    views.homes = [home("cloud", "Cloud"), home("laptop", "Work laptop")];
    const { entry, current } = page();

    entry("Work laptop").click();
    flushSync();
    expect(document.activeElement?.tagName).toBe("H3");
    expect(document.activeElement?.textContent).toBe("Work laptop");
    expect(current()).toBe("Work laptop");

    entry("Delete account").click();
    flushSync();
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "Delete account",
    );
    expect(current()).toBe("Delete account");
  });

  it("names each entry as its section's heading does, or its card's", () => {
    views.settings = settings;
    views.homes = [home("cloud", "Cloud")];
    const { target, nav } = page();
    const headings = [
      ...target.querySelectorAll<HTMLElement>(
        ".sections > section > h2, .section-head > h2, .cards > section > h3, .home h3",
      ),
    ].map((heading) => heading.textContent?.trim());
    const labels = [...nav().querySelectorAll("button")].map((button) =>
      button.textContent?.trim(),
    );
    expect([...headings, "Delete account"]).toEqual(labels);
  });
});
