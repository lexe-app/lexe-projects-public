// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ChatSummary,
  ChatView,
  HomeView,
  PlanView,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { computerDeleted } from "../main/homes";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import ChatPage from "./ChatPage.svelte";

const cloud: HomeView = {
  id: "h",
  name: "Cloud",
  kind: "cloud",
  state: { kind: "asleep" },
  selected: true,
  disk: null,
  deletion: null,
  sandbox: null,
  update: null,
  files_gone_before: null,
  connections: [],
  connect: { can: null, flow: null },
  files: { folder: null, file: null, changes_files: false },
  memory: { text: "", max_len: 8000, changed: null },
  secrets: { kept: [], change: null },
};

afterEach(() => {
  views.chat = null;
  views.chats = [];
  views.session = null;
});

describe("a chat's page, until the credit is read", () => {
  const WAKES = "It's asleep now, and wakes as you start to write.";
  const busy = (target: HTMLElement) =>
    target.querySelector("[aria-busy=true]")?.textContent?.trim();

  it("is its frame, quiet, then the welcome the read fits", () => {
    views.homes = [cloud];
    views.credits = null;
    const { target, text } = render(ChatPage, {});
    expect(target.querySelector("h1")?.textContent).toBe("New chat");
    expect(busy(target)).toBe("Loading");
    expect(text()).not.toContain("What should we do?");
    expect(target.querySelector("textarea")).toBeNull();

    views.credits = creditsView(null);
    flushSync();
    expect(busy(target)).toBeUndefined();
    expect(text()).toContain(WAKES);
    expect(target.querySelector("textarea")).not.toBeNull();
  });

  it("shows the plan once the read finds none", () => {
    views.homes = [cloud];
    views.credits = null;
    const { target, text } = render(ChatPage, {});
    expect(text()).not.toContain("Start your plan");
    expect(target.querySelector("textarea")).toBeNull();

    views.credits = creditsView("no_plan");
    flushSync();
    expect(target.querySelector("h2")?.textContent?.trim()).toBe(
      "Start your plan",
    );
    expect(text()).not.toContain("What should we do?");
    expect(target.querySelector("textarea")).toBeNull();
  });

  it("says why while lexe.bot can't be reached, in the core's words", () => {
    const error = { kind: "network", message: "Out of reach." } as const;
    const offline = { kind: "offline", error } as const;
    views.session = {
      kind: "ready",
      account: { sync: { state: offline } },
    } as SessionView;
    views.homes = [cloud];
    views.credits = null;
    const { target } = render(ChatPage, {});
    expect(busy(target)).toBe("Out of reach.");
    expect(target.querySelector("textarea")).toBeNull();
  });

  it("shows an open chat's messages, and its composer once read", () => {
    const chat: ChatView = {
      id: "c",
      home: "h",
      title: "Notes",
      model: null,
      run: "idle",
      model_quiet: false,
      waiting_since: null,
      pending: false,
      held: true,
      browser: false,
    };
    views.chat = chat;
    views.homes = [cloud];
    views.credits = null;
    const { target } = render(ChatPage, { routed: chat.id });
    expect(target.querySelector("h1")?.textContent).toBe("Notes");
    expect(target.querySelector("[aria-label=Messages]")).not.toBeNull();
    expect(target.querySelector("textarea")).toBeNull();

    views.credits = creditsView("no_plan");
    flushSync();
    expect(target.querySelector("textarea")).not.toBeNull();
  });
});

describe("the plan, for a home whose computer was deleted", () => {
  const gone: HomeView = {
    ...cloud,
    state: {
      kind: "no_computer",
      deleted_at: 1_700_000_000,
      next: "with_plan",
    },
  };

  it("says so under either heading, in the lead's place", () => {
    views.homes = [gone];
    views.credits = creditsView("broken");
    const { target, text } = render(ChatPage, {});
    const lead = () => [
      target.querySelector("h2")?.textContent?.trim(),
      target.querySelector("h2 + p")?.textContent,
    ];
    expect(lead()).toEqual(["Start your plan", computerDeleted(gone)]);
    expect(text()).not.toContain("lexe.bot runs on a plan.");

    views.credits = creditsView("lapsed");
    flushSync();
    expect(lead()).toEqual(["Your plan has lapsed", computerDeleted(gone)]);
  });
});

describe("the welcome on a computer", () => {
  const laptop: HomeView = {
    ...cloud,
    id: "m",
    name: "Work laptop",
    kind: "machine",
    state: { kind: "online", computer: "ready" },
  };
  const LEAD =
    "lexe.bot works on Work laptop here, in the folders that computer " +
    "shares with it. It can run programs there, keep files, and work on a " +
    "schedule.";

  it("says what lexe.bot does there, then any want of credit", () => {
    views.homes = [laptop];
    views.credits = creditsView(null);
    const { target } = render(ChatPage, {});
    const lead = () =>
      target.querySelector("h2 + p")?.textContent?.replace(/\s+/g, " ").trim();
    expect(lead()).toBe(LEAD);

    views.credits = creditsView("used_up");
    flushSync();
    expect(lead()).toBe(`${LEAD} Out: used_up. See your credit`);
  });
});

describe("a plan Lexe gave", () => {
  /** Jan 5, noon UTC: the same day everywhere. */
  const JAN_5 = Date.UTC(2027, 0, 5, 12) / 1000;
  // A month before it, as from Dec 29 the line says it is ending.
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(Date.UTC(2026, 11, 5, 12));
  });
  afterEach(() => vi.useRealTimers());
  const plan = (method: PlanView["method"]): PlanView => ({
    name: "lexe.bot",
    state: "active",
    paid_until: JAN_5,
    renews_by: null,
    renewal: null,
    method,
    allowance: null,
    comeback: null,
  });
  const chat: ChatSummary = {
    id: "c",
    home: "h",
    title: "Notes",
    updated_at: 0,
    run: "idle",
    pending: false,
    held: true,
  };

  it("says it is free by the greeting until the account has a chat", () => {
    views.homes = [cloud];
    views.credits = creditsView(null, { plan: plan("comp") });
    const { target, text } = render(ChatPage, {});
    expect(text()).toMatch(/lexe\.bot is free for you until Jan 5\b/);

    views.chats = [chat];
    flushSync();
    expect(text()).not.toContain("is free for you");

    // A paid month says nothing of it.
    views.chats = [];
    views.credits = creditsView(null, { plan: plan("card") });
    flushSync();
    expect(text()).not.toContain("is free for you");
    expect(target.querySelector("h2")?.textContent).toBe("What should we do?");
  });

  it("waits for a first sync to list the account's chats", () => {
    const session = (first_sync: boolean, kind: "connecting" | "live") =>
      ({
        kind: "ready",
        account: { sync: { state: { kind }, first_sync } },
      }) as SessionView;
    views.session = session(true, "connecting");
    views.homes = [cloud];
    views.credits = creditsView(null, { plan: plan("comp") });
    const { text } = render(ChatPage, {});
    expect(text()).toContain("What should we do?");
    expect(text()).not.toContain("is free for you");

    views.session = session(false, "live");
    flushSync();
    expect(text()).toMatch(/lexe\.bot is free for you until Jan 5\b/);
  });

  it("says it is ending in its last days, in place of that", () => {
    vi.setSystemTime(Date.UTC(2027, 0, 1, 12));
    views.homes = [cloud];
    views.credits = creditsView(null, { plan: plan("comp") });
    const { text } = render(ChatPage, {});
    expect(text()).toContain(
      "Your free time ends Jan 5. Add a card to keep going.",
    );
    expect(text()).not.toContain("is free for you");
  });
});
