// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  HomeView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import { diskRow } from "../main/homes";
import { render } from "../test/mount.svelte";
import { verificationView } from "../test/verification";
import { ABOUT_TITLE } from "./about";
import { memoryBlock } from "./memory";
import SettingsPage from "./SettingsPage.svelte";
import { ADD_EMAIL, homeTitle } from "./sections";

connect({ subscribe() {}, dispatch() {} } as unknown as Client);
beforeEach(() => {
  vi.stubGlobal("Notification", { permission: "default" });
});
afterEach(() => {
  vi.unstubAllGlobals();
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
    label: "Before the agent sends mail",
    detail: "",
    mail: "",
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
  version: "lexe.bot 0.1.2",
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
  new_chat: { kind: "plain", suggestions: [] },
  files: {
    folder: null,
    file: null,
    changes_files: false,
    has_trash: false,
    trash: null,
  },
  memory: { text: "", max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
  level: null,
  enclave: null,
});

/** Settings, and its nav: each entry's words. */
function page() {
  const shown = render(SettingsPage, { account, ondelete: () => {} });
  const nav = () =>
    shown.target.querySelector<HTMLElement>(
      "nav[aria-label='Settings sections']",
    )!;
  const entries = () =>
    [...nav().querySelectorAll("button")].map((button) =>
      button.textContent?.trim(),
    );
  const entry = (name: string) =>
    [...nav().querySelectorAll("button")].find(
      (button) => button.textContent?.trim() === name,
    )!;
  const current = () =>
    nav().querySelector("[aria-current=location]")?.textContent?.trim();
  const words = (headings: string) =>
    [...shown.target.querySelectorAll(headings)].map((heading) =>
      heading.textContent?.trim(),
    );
  /** The titles of the page's sections. */
  const sections = () => words(".sections > section > h2, .section-head > h2");
  /** The titles of the cards of the section that `title` heads. */
  const cards = (title: string) =>
    words(`section[aria-labelledby=${title}] > .cards > section > h3`);
  return { ...shown, nav, entries, entry, current, sections, cards };
}

describe("Settings' nav", () => {
  it("lists the five sections, Agent and Verification once they come, and nothing under them", () => {
    views.homes = [home("cloud", "Cloud"), home("laptop", "Work laptop")];
    const { nav, entries, sections } = page();
    expect(entries()).toEqual(["Account", "Homes", "This device"]);

    views.settings = settings;
    flushSync();
    expect(entries()).toEqual([
      "Account",
      "Agent",
      "Homes",
      "This device",
      "Verification",
    ]);
    expect(nav().querySelector("ul ul")).toBeNull();
    expect(sections()).toEqual(entries());
  });

  it("goes to a section's heading, marked, with the address as it was", () => {
    views.settings = settings;
    views.homes = [home("cloud", "Cloud")];
    const { entry, current } = page();
    const address = location.href;
    const visits = history.length;

    entry("Homes").click();
    flushSync();
    expect(document.activeElement?.tagName).toBe("H2");
    expect(document.activeElement?.id).toBe("homes-title");
    expect(current()).toBe("Homes");
    expect([location.href, history.length]).toEqual([address, visits]);

    entry("Verification").click();
    flushSync();
    expect(document.activeElement?.textContent).toBe("Verification");
    expect(current()).toBe("Verification");
  });

  it("scrolls itself just far enough to show the marked entry, clear of its fade", () => {
    views.settings = settings;
    const { nav, entry } = page();
    // A nav 132 px high, whose entries are 32 px each, one under another.
    const buttons = [...nav().querySelectorAll("button")];
    Object.defineProperty(nav(), "clientHeight", { value: 132 });
    buttons.forEach((button, i) => {
      Object.defineProperty(button, "offsetTop", { value: 32 * i });
      Object.defineProperty(button, "offsetHeight", { value: 32 });
    });
    const go = (i: number) => {
      entry(buttons[i].textContent!.trim()).click();
      flushSync();
      return nav().scrollTop;
    };

    expect(go(1)).toBe(0);
    expect(go(4)).toBe(5 * 32 + 32 - 132);
    expect(go(3)).toBe(5 * 32 + 32 - 132);
    expect(go(2)).toBe(2 * 32 - 32);
  });
});

describe("Settings' page", () => {
  it("has Account's cards in order, then Delete account", () => {
    views.settings = settings;
    const { target, cards } = page();
    expect(cards("account-title")).toEqual([
      "Account number",
      "Email",
      "Password",
      "Recovery code",
      "About you",
    ]);
    const account = target.querySelector(
      "section[aria-labelledby=account-title]",
    );
    expect(account?.lastElementChild?.getAttribute("aria-label")).toBe(
      "Delete account",
    );
  });

  it("has no card for what there is nothing to say or set of", () => {
    views.settings = settings;
    const { cards } = page();
    expect(cards("agent-title")).toContain("While you're away");
    expect(cards("device-title")).toContain("Notifications");

    vi.stubGlobal("Notification", undefined);
    views.settings = { ...settings, deposit: { kind: "no_cloud_home" } };
    const without = page();
    expect(without.cards("agent-title")).toEqual([
      "Model for new chats",
      "Approvals",
      "Memory",
    ]);
    expect(without.cards("device-title")).toEqual([
      "Appearance",
      "Copies of files",
      "Lock and sign out",
    ]);
  });

  it("has five lists of options, each a radio group with one chosen", () => {
    views.settings = settings;
    const { target } = page();
    const groups = [...target.querySelectorAll("fieldset")];
    const lists = groups.map((group) => {
      const radios = [
        ...group.querySelectorAll<HTMLInputElement>("[type=radio]"),
      ];
      const names = new Set(radios.map((radio) => radio.name));
      const title =
        group.querySelector("legend") ??
        target.querySelector(`#${group.getAttribute("aria-labelledby")}`);
      const chosen = radios
        .filter((radio) => radio.checked)
        .map((radio) => radio.closest("label")?.textContent?.trim());
      return [title?.textContent, [...names], radios.length, chosen];
    });
    expect(lists).toEqual([
      ["Time zone", ["tz"], 2, [expect.stringMatching(/^Same as my device/)]],
      ["Before the agent changes things", ["mode"], 2, ["Ask me first"]],
      [settings.send.label, ["send"], 2, ["Ask me first"]],
      ["Appearance", ["theme"], 3, ["System"]],
      ["Copies of files", ["file-cache"], 4, ["100 MB"]],
    ]);
  });

  it("has each place that a link from elsewhere focuses", () => {
    views.settings = settings;
    const disk = { label: "Disk", usage: "", fraction: 0.5, warning: null };
    const laptop = { ...home("laptop", "Work laptop"), disk } as HomeView;
    views.homes = [laptop];
    page();
    const targets = [
      ADD_EMAIL,
      ABOUT_TITLE,
      homeTitle(laptop),
      diskRow(laptop),
      memoryBlock(laptop.id),
      "verification-title",
    ];
    const focused = targets.map((id) => {
      document.getElementById(id)?.focus();
      return document.activeElement?.id;
    });
    expect(focused).toEqual(targets);
  });
});
