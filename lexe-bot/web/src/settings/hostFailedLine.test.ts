// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Block,
  ChatView,
  HomeState,
  HomeView,
  HostCheckView,
  ProofView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import ChatPage from "../chat/ChatPage.svelte";
import { NO_BLOCKS } from "../lib/blocks";
import { views } from "../lib/views.svelte";
import Sidebar from "../main/Sidebar.svelte";
import { until } from "../test/app";
import { creditsView } from "../test/credits";
import { sizeMessageList } from "../test/list";
import { render } from "../test/mount.svelte";
import { proof, UNCHECKED, verificationView } from "../test/verification";
import HostFailedLine from "./HostFailedLine.svelte";
import { HOST_FAILED, hostFailed } from "./verification";

const now = new Date(2026, 11, 8, 12).getTime();
const MIN = 60_000;

/** A check that passed at `at`, proving `p`. */
const passed = (at: number, p: ProofView | null = proof()): HostCheckView => ({
  passed: { at, proof: p },
  failed: null,
});

const failure = { at: now - MIN, error: "Timed out." };

/** A check that failed at last, after a pass. */
const failed = { ...passed(now - 5 * MIN), failed: failure };

/** What the line says. */
const LINE = "✗ Cloud's server failed a check. See why";

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** Settings with the cloud home's last check `check`. */
const settings = (check: HostCheckView) =>
  ({
    send: {},
    verification: verificationView({ cloud_home: check }),
  }) as unknown as SettingsView;

const home = (
  kind: HomeView["kind"],
  state: HomeState,
  id = kind,
): HomeView => ({
  id,
  name: kind === "cloud" ? "Cloud" : "Work laptop",
  kind,
  state,
  selected: kind === "cloud",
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
  memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
  level: null,
  enclave: null,
});

const ASLEEP: HomeState = { kind: "asleep" };
const ONLINE: HomeState = { kind: "online", computer: "ready" };

sizeMessageList();

afterEach(() => {
  vi.useRealTimers();
  views.settings = null;
  views.homes = [];
  views.credits = null;
  views.chat = null;
  views.blocks = NO_BLOCKS;
});

describe("whether a home's host failed", () => {
  it("is so only of the cloud home, after a failed check", () => {
    const cloud = home("cloud", ONLINE);
    expect(hostFailed(settings(failed), cloud)).toBe(true);
    expect(hostFailed(settings({ passed: null, failed: failure }), cloud)).toBe(
      true,
    );
    expect(hostFailed(settings(failed), home("machine", ONLINE))).toBe(false);
    expect(hostFailed(null, cloud)).toBe(false);
  });

  it("isn't so after a pass, or before a check", () => {
    const cloud = home("cloud", ONLINE);
    for (const check of [passed(now), passed(now, null), UNCHECKED]) {
      expect(hostFailed(settings(check), cloud)).toBe(false);
    }
  });
});

describe("the failed-check line", () => {
  it("links to Settings' Verification", async () => {
    const page = document.createElement("div");
    page.className = "settings";
    page.scrollTo = vi.fn();
    const title = document.createElement("h2");
    title.id = "verification-title";
    title.tabIndex = -1;
    const focus = vi.spyOn(title, "focus");
    page.append(title);
    const onnavigate = vi.fn();
    const { target } = render(HostFailedLine, { onnavigate });
    document.body.append(page);
    const link = target.querySelector("a")!;
    expect(words(link)).toBe(LINE);
    expect(HOST_FAILED).toBe("Cloud's server failed a check");
    expect(link.querySelector(".mark")?.getAttribute("aria-hidden")).toBe(
      "true",
    );
    expect(link.getAttribute("href")).toBe("/settings/verification");

    link.click();
    expect(location.pathname).toBe("/settings/verification");
    expect(onnavigate).toHaveBeenCalledOnce();
    await until(() => expect(document.activeElement).toBe(title));
    // The page comes to its top, and the focus leaves it there.
    expect(page.scrollTo).toHaveBeenCalledOnce();
    expect(page.scrollTo).toHaveBeenCalledWith(
      expect.objectContaining({ top: 0 }),
    );
    expect(focus).toHaveBeenCalledWith({ preventScroll: true });
  });
});

describe("the failed-check line in the homes list", () => {
  const account = {
    number: "1234 567 894",
    email: null,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
  } as unknown as AccountView;

  /** The sidebar with `homes`; each row's failed-check line, if it has one. */
  function rows(homes: HomeView[], check: HostCheckView) {
    vi.useFakeTimers({ now });
    views.homes = homes;
    views.credits = creditsView(null);
    views.settings = settings(check);
    const { target } = render(Sidebar, {
      account,
      current: null,
      page: "chat",
      onnavigate: () => {},
    });
    return [...target.querySelectorAll(".home")].map(
      (row) => words(row.querySelector("a.host-failed")) ?? null,
    );
  }

  it("shows on the cloud home's row after a failed check, and only then", () => {
    const homes = [home("cloud", ASLEEP), home("machine", ONLINE)];
    expect(rows(homes, failed)).toEqual([LINE, null]);
    expect(rows(homes, passed(now - 5 * MIN))).toEqual([null, null]);
    expect(rows(homes, passed(now, null))).toEqual([null, null]);
    expect(rows(homes, UNCHECKED)).toEqual([null, null]);
  });

  it("gives way to a wake's step", () => {
    const waking: HomeState = { kind: "waking", step: "verifying" };
    expect(rows([home("cloud", waking)], failed)).toEqual([null]);
  });
});

describe("the failed-check line on a chat's page", () => {
  const chat: ChatView = {
    id: "c",
    home: "cloud",
    title: "Notes",
    model: null,
    run: "idle",
    model_quiet: false,
    cost: null,
    waiting_since: null,
    pending: false,
    held: true,
    browser: false,
    bot: null,
    level: null,
  };

  const hello: Block = {
    key: "u",
    at: null,
    content: {
      kind: "user",
      node: "u",
      text: "Hello",
      attachments: [],
      mine: true,
      routine: null,
      continues: false,
      branches: null,
      cost: null,
    },
  };

  /** The page of `chat` on `on`, or a new chat's; the list's rows. */
  function page(
    on: HomeView,
    open: ChatView | null,
    check: HostCheckView = failed,
  ) {
    vi.useFakeTimers({ now, toFake: ["Date"] });
    views.homes = [{ ...on, selected: true }];
    views.credits = creditsView(null);
    views.settings = settings(check);
    views.chat = open && { ...open, home: on.id };
    views.blocks = open ? { chat: open.id, items: [hello] } : NO_BLOCKS;
    const shown = render(ChatPage, { routed: open?.id ?? null });
    const rows = () =>
      [...shown.target.querySelectorAll(".window > li")].map(words);
    return { ...shown, rows };
  }

  it("heads a chat on the cloud home, before its first message", () => {
    const { rows } = page(home("cloud", ONLINE), chat);
    expect(rows()).toEqual([LINE, "Hello"]);
  });

  it("isn't there after a pass, nor on a computer's chat", () => {
    const passes = page(home("cloud", ONLINE), chat, passed(now));
    expect(passes.rows()).toEqual(["Hello"]);
    const { rows, target } = page(home("machine", ONLINE), chat);
    expect(rows()).toEqual(["Hello"]);
    expect(target.querySelector("a.host-failed")).toBeNull();
  });

  it("follows a new chat's lead on the cloud home", () => {
    const { lines } = page(home("cloud", ASLEEP), null);
    const all = lines();
    const at = all.indexOf(LINE);
    expect(all[at - 1]).toMatch(/^Ask about anything\. /);
    const passes = page(home("cloud", ASLEEP), null, passed(now));
    expect(passes.lines()).not.toContain(LINE);
  });
});
