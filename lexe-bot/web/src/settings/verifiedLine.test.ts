// @vitest-environment happy-dom
import { flushSync } from "svelte";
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
import { creditsView } from "../test/credits";
import { sizeMessageList } from "../test/list";
import { render } from "../test/mount.svelte";
import { proof, UNCHECKED, verificationView } from "../test/verification";
import VerifiedLine from "./VerifiedLine.svelte";
import {
  HOST_FAILED,
  verifiedCheck,
  verifiedShown,
  verifiedText,
} from "./verification";

const now = new Date(2026, 11, 8, 12).getTime();
const MIN = 60_000;

/** A check that passed at `at`, proving `p`. */
const passed = (at: number, p: ProofView | null = proof()): HostCheckView => ({
  passed: { at, proof: p },
  failed: null,
});

const failure = { at: now - MIN, error: "Timed out." };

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
  connect: { can: null, flow: null },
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

describe("the verified line's words", () => {
  const text = (at: number, short = false) =>
    verifiedText(passed(at), () => now, short);

  it("says how long ago, then at what time, then on what day", () => {
    expect(text(now)).toBe("Verified by your browser just now");
    expect(text(now - MIN + 1)).toBe("Verified by your browser just now");
    expect(text(now - MIN)).toBe("Verified by your browser 1 min ago");
    expect(text(now - 59 * MIN)).toBe("Verified by your browser 59 min ago");
    const morning = new Date(2026, 11, 8, 8, 44).getTime();
    expect(text(morning)).toBe("Verified by your browser at 8:44 AM");
    const lastNight = new Date(2026, 11, 7, 23, 59).getTime();
    expect(text(lastNight)).toBe("Verified by your browser on Dec 7");
    const lastYear = new Date(2025, 11, 9, 9).getTime();
    expect(text(lastYear)).toBe("Verified by your browser on Dec 9, 2025");
  });

  it("says only when, in its short form", () => {
    expect(text(now - 5 * MIN, true)).toBe("Verified 5 min ago");
  });

  it("says just now of a time past the clock's", () => {
    expect(text(now + 5 * MIN)).toBe("Verified by your browser just now");
  });

  it("says nothing before a check, or without a proof", () => {
    expect(verifiedShown(UNCHECKED)).toBe(false);
    expect(verifiedShown(passed(now, null))).toBe(false);
    expect(verifiedShown(passed(now))).toBe(true);
  });

  it("says a failure after a pass, and reads no clock for it", () => {
    const clock = vi.fn(() => now);
    for (const check of [
      { ...passed(now - 5 * MIN), failed: failure },
      { ...passed(now - 5 * MIN, null), failed: failure },
      { passed: null, failed: failure },
    ]) {
      expect(verifiedShown(check)).toBe(true);
      expect(verifiedText(check, clock)).toBe(HOST_FAILED);
    }
    expect(HOST_FAILED).toBe("The host failed a check");
    expect(clock).not.toHaveBeenCalled();
  });
});

describe("the verified line", () => {
  it("links to Settings' Verification, named without its mark", async () => {
    vi.useFakeTimers({ now, toFake: ["Date"] });
    const section = document.createElement("section");
    section.scrollIntoView = vi.fn();
    const title = document.createElement("h2");
    title.id = "verification-title";
    title.tabIndex = -1;
    const focus = vi.spyOn(title, "focus");
    section.append(title);
    const onnavigate = vi.fn();
    const { target } = render(VerifiedLine, {
      check: passed(now - 5 * MIN),
      onnavigate,
    });
    document.body.append(section);
    const link = target.querySelector("a")!;
    expect(words(link)).toBe("✓ Verified by your browser 5 min ago");
    expect(link.getAttribute("aria-label")).toBe(
      "Verified by your browser 5 min ago. See what was checked.",
    );
    expect(link.querySelector(".mark")?.getAttribute("aria-hidden")).toBe(
      "true",
    );
    expect(link.getAttribute("href")).toBe("/settings");

    link.click();
    expect(location.pathname).toBe("/settings");
    expect(onnavigate).toHaveBeenCalledOnce();
    await vi.waitFor(() => expect(document.activeElement).toBe(title));
    // The whole section comes to the top, and the focus leaves it there.
    expect(section.scrollIntoView).toHaveBeenCalledOnce();
    expect(focus).toHaveBeenCalledWith({ preventScroll: true });
  });

  it("marks a failure as one", () => {
    const { target } = render(VerifiedLine, {
      check: { ...passed(now), failed: failure },
    });
    const link = target.querySelector("a")!;
    expect(words(link)).toBe("✗ The host failed a check");
    expect(link.classList).toContain("failed");
    expect(link.getAttribute("aria-label")).toBe(
      "The host failed a check. See what was checked.",
    );
  });

  it("moves on as the shared clock ticks", () => {
    vi.useFakeTimers({ now });
    const { target } = render(VerifiedLine, { check: passed(now - 30_000) });
    expect(words(target)).toBe("✓ Verified by your browser just now");
    vi.advanceTimersByTime(30_000);
    flushSync();
    expect(words(target)).toBe("✓ Verified by your browser 1 min ago");
  });
});

describe("the verified line in the homes list", () => {
  const account = {
    number: "1234 567 894",
    email: null,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
  } as unknown as AccountView;

  /** The sidebar with `homes`; each row's verified line, if it has one. */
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
      (row) => words(row.querySelector("a.verified")) ?? null,
    );
  }

  it("shows, short, on the cloud home's row and never a computer's", () => {
    const homes = [home("cloud", ASLEEP), home("machine", ONLINE)];
    expect(rows(homes, passed(now - 5 * MIN))).toEqual([
      "✓ Verified 5 min ago",
      null,
    ]);
    const shown = settings(passed(now));
    expect(verifiedCheck(shown, home("machine", ONLINE))).toBeNull();
    expect(verifiedCheck(shown, home("cloud", ONLINE))).not.toBeNull();
    expect(verifiedCheck(null, home("cloud", ONLINE))).toBeNull();
  });

  it("gives way to a wake's step", () => {
    const waking: HomeState = { kind: "waking", step: "verifying" };
    expect(rows([home("cloud", waking)], passed(now))).toEqual([null]);
    expect(rows([home("cloud", ONLINE)], passed(now))).toEqual([
      "✓ Verified just now",
    ]);
  });

  it("shows nothing without a proof, and a failure after a pass", () => {
    const cloud = [home("cloud", ASLEEP)];
    expect(rows(cloud, passed(now, null))).toEqual([null]);
    expect(rows(cloud, UNCHECKED)).toEqual([null]);
    const failed = { ...passed(now - 5 * MIN), failed: failure };
    expect(rows(cloud, failed)).toEqual(["✗ The host failed a check"]);
  });
});

describe("the verified line on a chat's page", () => {
  const chat: ChatView = {
    id: "c",
    home: "cloud",
    title: "Notes",
    model: null,
    run: "idle",
    model_quiet: false,
    waiting_since: null,
    pending: false,
    held: true,
    browser: false,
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
      branches: null,
    },
  };

  /** The page of `chat` on `on`, or a new chat's; the list's rows. */
  function page(on: HomeView, open: ChatView | null) {
    vi.useFakeTimers({ now, toFake: ["Date"] });
    views.homes = [{ ...on, selected: true }];
    views.credits = creditsView(null);
    views.settings = settings(passed(now - 5 * MIN));
    views.chat = open && { ...open, home: on.id };
    views.blocks = open ? { chat: open.id, items: [hello] } : NO_BLOCKS;
    const shown = render(ChatPage, { routed: open?.id ?? null });
    const rows = () =>
      [...shown.target.querySelectorAll(".window > li")].map(words);
    return { ...shown, rows };
  }

  it("heads a chat on the cloud home, before its first message", () => {
    const { rows } = page(home("cloud", ONLINE), chat);
    expect(rows()).toEqual(["✓ Verified by your browser 5 min ago", "Hello"]);
  });

  it("isn't on a computer's chat", () => {
    const { rows, target } = page(home("machine", ONLINE), chat);
    expect(rows()).toEqual(["Hello"]);
    expect(target.querySelector("a.verified")).toBeNull();
  });

  it("follows a new chat's lead on the cloud home", () => {
    const { lines } = page(home("cloud", ASLEEP), null);
    const all = lines();
    const at = all.indexOf("✓ Verified by your browser 5 min ago");
    expect(all[at - 1]).toMatch(/^Ask about anything\. /);
  });
});
