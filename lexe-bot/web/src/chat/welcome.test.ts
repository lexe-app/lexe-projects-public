// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ChatSummary,
  ChatView,
  Client,
  HomeView,
  Intent,
  ModelView,
  SessionView,
  SettingsView,
  WhyOut,
} from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import { computerDeleted } from "../main/homes";
import { activePlan, creditsView, freeView } from "../test/credits";
import { render } from "../test/mount.svelte";
import { verificationView } from "../test/verification";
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
};

afterEach(() => {
  views.chat = null;
  views.chats = [];
  views.session = null;
});

describe("a chat's page, until the credit is read", () => {
  const LEAD = "Ask about anything. Only you can read your chats and files.";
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
    expect(text()).toContain(LEAD);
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
      cost: null,
      waiting_since: null,
      pending: false,
      held: true,
      browser: false,
      bot: null,
      level: null,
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

describe("the free tier's limit, in the composer's place", () => {
  const LIMIT = "You have used your free credits for now.";
  /** Out on the free tier for `why`, its words offering the plan or not. */
  const out = (why: WhyOut, offers_plan: boolean) =>
    creditsView(why, {
      free: freeView("Free", {
        lead: { before: LIMIT, at: null, after: "" },
        offers_plan,
      }),
    });
  const left = creditsView(null, {
    free: freeView("62 free credits left today"),
  });
  const chat: ChatView = {
    id: "c",
    home: "h",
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
  /** The limit: in a new chat's welcome, or an open chat's foot. */
  const limit = (target: HTMLElement) => target.querySelector(".free-out");
  /** The limit's controls, by their words, each outlined or not. */
  const controls = (target: HTMLElement) =>
    [...(limit(target)?.querySelectorAll(".controls a") ?? [])].map((a) => [
      a.textContent?.trim(),
      a.classList.contains("secondary"),
    ]);
  /** The intents sent, of `kind`. */
  let sent: (kind: Intent["kind"]) => Intent[];

  beforeEach(() => {
    const intents: Intent[] = [];
    const dispatch = (intent: Intent) => intents.push(intent);
    connect({ subscribe() {}, dispatch } as unknown as Client);
    sent = (kind) => intents.filter((intent) => intent.kind === kind);
    views.homes = [cloud];
  });
  afterEach(() => {
    views.settings = null;
  });

  it("stands in a new chat's welcome, with nothing in the foot", () => {
    views.credits = out("day_spent", true);
    const { target } = render(ChatPage, {});
    expect(limit(target)?.classList.contains("welcome")).toBe(true);
    expect(limit(target)?.getAttribute("role")).toBe("status");
    expect(limit(target)?.querySelector(".why p")?.textContent).toBe(LIMIT);
    expect(controls(target)).toEqual([["Start the plan", false]]);
    expect(target.querySelector(".foot")).toBeNull();
    expect(target.querySelector("h2")).toBeNull();
  });

  it("keeps a new chat's lines of a deleted computer and a failed check", () => {
    const gone: HomeView = {
      ...cloud,
      state: {
        kind: "no_computer",
        deleted_at: 1_700_000_000,
        next: "with_plan",
      },
    };
    views.homes = [gone];
    const failed = { passed: null, failed: { at: 0, error: "Timed out." } };
    views.settings = {
      send: {},
      verification: verificationView({ cloud_home: failed }),
    } as unknown as SettingsView;
    views.credits = out("day_spent", true);
    const { text } = render(ChatPage, {});
    expect(text()).toContain(computerDeleted(gone));
    expect(text()).toContain("Cloud's server failed a check");
    expect(text()).toContain(LIMIT);
  });

  it("takes an open chat's box, its focus, and gives both back", () => {
    views.chat = chat;
    views.credits = left;
    const { target, fill } = render(ChatPage, { routed: chat.id });
    fill(".composer textarea", "Plan a trip");
    target.querySelector<HTMLElement>(".composer textarea")!.focus();

    views.credits = out("day_spent", true);
    flushSync();
    expect(target.querySelector("textarea")).toBeNull();
    const foot = target.querySelector(".foot.free-out");
    expect(foot?.getAttribute("role")).toBe("status");
    expect(document.activeElement).toBe(foot?.querySelector("p"));
    expect(document.activeElement?.textContent).toBe(LIMIT);
    // Outlined, as the person came to read the chat.
    expect(controls(target)).toEqual([["Start the plan", true]]);

    views.credits = left;
    flushSync();
    const box = target.querySelector<HTMLTextAreaElement>(".composer textarea");
    expect(box?.value).toBe("Plan a trip");
    expect(document.activeElement).toBe(box);
  });

  it("shows Stop beside it while the open chat's turn can stop", () => {
    views.chat = { ...chat, run: "thinking" };
    views.credits = out("day_spent", true);
    const { target } = render(ChatPage, { routed: chat.id });
    const stop = () =>
      limit(target)?.querySelector<HTMLElement>(".why [aria-label=Stop]");
    stop()?.click();
    expect(sent("stop")).toEqual([{ kind: "stop", chat: chat.id }]);

    views.chat = { ...chat, run: "stopping" };
    flushSync();
    expect(stop()).toBeNull();
  });

  it("offers the plan by a button only where its words do", () => {
    const cases: [WhyOut, boolean][] = [
      ["day_spent", true],
      ["day_spent", false],
      ["sign_in", false],
    ];
    for (const [why, offers] of cases) {
      views.credits = out(why, offers);
      const { target } = render(ChatPage, {});
      expect(limit(target)?.querySelector("p")?.textContent).toBe(LIMIT);
      const plan = offers ? [["Start the plan", false]] : [];
      expect(controls(target), why).toEqual(plan);
    }
  });

  it("offers a door's own step first, the plan after it if offered", () => {
    for (const offers of [true, false]) {
      views.credits = out("door", offers);
      const { target } = render(ChatPage, {});
      expect(controls(target)).toEqual([
        ["Add an email address", false],
        ...(offers ? [["Start the plan", true]] : []),
      ]);
    }
  });

  it("leaves the box where it has no words", () => {
    views.credits = creditsView("day_spent", {
      why_out_message: null,
      free: freeView("Free"),
    });
    const { target } = render(ChatPage, {});
    expect(limit(target)).toBeNull();
    expect(target.querySelector(".composer textarea")).not.toBeNull();
  });

  it("leaves a halted home's notice alone in a new chat", () => {
    const halt = {
      title: "Cloud stopped",
      body: "Cloud stopped to keep your data safe.",
      action: "Start over",
      confirm: "Start Cloud over?",
    };
    views.homes = [{ ...cloud, state: { kind: "halted", halt } }];
    views.credits = out("day_spent", true);
    const { target, text } = render(ChatPage, {});
    expect(text()).toContain(halt.body);
    expect(limit(target)).toBeNull();
    expect(target.querySelector(".foot")).toBeNull();
  });
});

describe("Cloud's computer, its credits spent", () => {
  const GOES_ON =
    "You have used the credits your cloud computer runs on. Your agent goes " +
    "on without it, or start the plan to give it one again.";
  const STOPS =
    "You have used the credits your cloud computer runs on. Start the plan " +
    "to go on.";
  /** Cloud goes on without its computer, its words offering the plan or not. */
  const goesOn = (offers_plan: boolean) =>
    creditsView(null, {
      free: freeView("62 free credits left today", {
        computer_spent: { words: GOES_ON, offers_plan },
      }),
    });
  const laptop: HomeView = {
    ...cloud,
    id: "m",
    name: "Work laptop",
    kind: "machine",
    selected: false,
    state: { kind: "online", computer: "ready" },
  };
  const chat: ChatView = {
    id: "c",
    home: "h",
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
  /** The plan's buttons beside the words, each outlined or not. */
  const plan = (target: HTMLElement) =>
    [...target.querySelectorAll(".spent a")].map((a) => [
      a.textContent?.trim(),
      a.classList.contains("secondary"),
    ]);
  const box = (target: HTMLElement) =>
    target.querySelector(".composer textarea");

  beforeEach(() => {
    connect({ subscribe() {}, dispatch() {} } as unknown as Client);
    views.homes = [cloud];
  });

  it("says Cloud goes on without it in a new chat's lead, by the box", () => {
    views.credits = goesOn(true);
    const { target } = render(ChatPage, {});
    expect(target.querySelector("h2 + p")?.textContent?.trim()).toBe(GOES_ON);
    expect(plan(target)).toEqual([["Start the plan", false]]);
    expect(box(target)).not.toBeNull();
  });

  it("says so above an open chat's box, the plan outlined", () => {
    views.chat = chat;
    views.credits = goesOn(true);
    const { target } = render(ChatPage, { routed: chat.id });
    const spent = target.querySelector(".foot .spent");
    expect(spent?.getAttribute("role")).toBe("status");
    expect(spent?.querySelector("p")?.textContent).toBe(GOES_ON);
    expect(plan(target)).toEqual([["Start the plan", true]]);
    expect(box(target)).not.toBeNull();
  });

  it("offers no plan where its words don't", () => {
    for (const routed of [null, chat.id]) {
      views.chat = routed ? chat : null;
      views.credits = goesOn(false);
      const { target, text } = render(ChatPage, { routed });
      expect(text()).toContain(GOES_ON);
      expect(plan(target)).toEqual([]);
    }
  });

  it("says nothing of it on another home", () => {
    views.homes = [
      { ...cloud, selected: false },
      { ...laptop, selected: true },
    ];
    views.credits = goesOn(true);
    const { target, text } = render(ChatPage, {});
    expect(text()).not.toContain(GOES_ON);
    expect(box(target)).not.toBeNull();
  });

  it("stops Cloud's chats alone where Cloud can't go on", () => {
    views.credits = creditsView("computer_spent", {
      why_out_message: STOPS,
      free: freeView("62 free credits left today", {
        lead: { before: STOPS, at: null, after: "" },
        offers_plan: true,
      }),
    });
    const { target } = render(ChatPage, {});
    const why = () => target.querySelector(".free-out .why p")?.textContent;
    expect(why()).toBe(STOPS);
    expect(box(target)).toBeNull();

    views.homes = [
      { ...cloud, selected: false },
      { ...laptop, selected: true },
    ];
    flushSync();
    expect(why()).toBeUndefined();
    expect(box(target)).not.toBeNull();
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
    const { target } = render(ChatPage, {});
    const lead = () => [
      target.querySelector("h2")?.textContent?.trim(),
      target.querySelector("h2 + p")?.textContent,
    ];
    expect(lead()).toEqual(["Start your plan", computerDeleted(gone)]);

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
    "lexe.bot works here in the folders that Work laptop shares with it.";

  it("says where lexe.bot works there, or any want of credit", () => {
    views.homes = [laptop];
    views.credits = creditsView(null);
    const { target } = render(ChatPage, {});
    const lead = () =>
      target.querySelector("h2 + p")?.textContent?.replace(/\s+/g, " ").trim();
    expect(lead()).toBe(LEAD);

    views.credits = creditsView("used_up");
    flushSync();
    expect(lead()).toBe("Out: used_up. See your credit");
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
  /** Free, as Lexe gave it, or paid for. */
  const plan = (free: boolean) => activePlan(JAN_5, { free });
  const chat: ChatSummary = {
    id: "c",
    home: "h",
    title: "Notes",
    updated_at: 0,
    run: "idle",
    pending: false,
    held: true,
    unread: false,
    bot: null,
    level: null,
  };

  it("says it is free by the greeting until the account has a chat", () => {
    views.homes = [cloud];
    views.credits = creditsView(null, { plan: plan(true) });
    const { target, text } = render(ChatPage, {});
    expect(text()).toMatch(/lexe\.bot is free for you until Jan 5\b/);

    views.chats = [chat];
    flushSync();
    expect(text()).not.toContain("is free for you");

    // A paid month says nothing of it.
    views.chats = [];
    views.credits = creditsView(null, { plan: plan(false) });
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
    views.credits = creditsView(null, { plan: plan(true) });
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
    views.credits = creditsView(null, { plan: plan(true) });
    const { text } = render(ChatPage, {});
    expect(text()).toContain(
      "Your free plan ends Jan 5. Add a payment method to keep the plan.",
    );
    expect(text()).not.toContain("is free for you");
  });
});

describe("a model picked in the composer", () => {
  const FLASH: ModelView = {
    id: "deepseek-v4-1-flash",
    name: "DeepSeek V4.1 Flash 1214",
    default: true,
    relative_cost: null,
    price: null,
    sees_images: true,
    with_plan: null,
    level: "tee",
  };
  const GLM: ModelView = { ...FLASH, id: "glm-5.3", name: "GLM 5.3" };
  /** The settings, naming `model` for new chats, with the rest they need. */
  const settings = (model: string | null) =>
    ({
      model,
      model_fixed: false,
      new_chat_model: model ?? FLASH.id,
      mode: "auto",
      send: { mode: "ask" },
      memory: false,
      verification: verificationView(),
    }) as SettingsView;
  const chat: ChatView = {
    id: "c",
    home: "h",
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
  /** The intents sent, of `kind`. */
  let sent: (kind: Intent["kind"]) => Intent[];

  beforeEach(() => {
    const intents: Intent[] = [];
    const dispatch = (intent: Intent) => intents.push(intent);
    connect({ subscribe() {}, dispatch } as unknown as Client);
    sent = (kind) => intents.filter((intent) => intent.kind === kind);
    views.homes = [cloud];
    views.credits = creditsView(null);
    views.models = [FLASH, GLM];
  });
  afterEach(() => {
    views.models = [];
    views.settings = null;
  });

  /** The composer's model picker, its label naming the model shown. */
  const picker = (target: HTMLElement) =>
    target.querySelector<HTMLElement>(".composer [aria-label^='Model:']")!;

  /** Picks the model named `name` in the composer's picker. */
  async function pick(target: HTMLElement, name: string) {
    picker(target).click();
    flushSync();
    const row = () =>
      [...document.querySelectorAll<HTMLElement>("[role=menuitemradio]")].find(
        (r) => r.querySelector(".name")?.textContent === name,
      );
    await vi.waitFor(() => expect(row()).toBeDefined());
    row()!.click();
    flushSync();
  }

  it("for a new chat, is the settings' too, the rest as is", async () => {
    views.settings = settings(null);
    const { target } = render(ChatPage, {});
    await pick(target, "GLM 5.3");
    expect(sent("set_settings")).toEqual([
      {
        kind: "set_settings",
        model: GLM.id,
        model_fixed: false,
        mode: "auto",
        send: "ask",
        memory: false,
      },
    ]);
    // It shows at once, before the settings come back.
    expect(picker(target).getAttribute("aria-label")).toBe("Model: GLM 5.3");
  });

  it("writes nothing that the settings name already", async () => {
    views.settings = settings(GLM.id);
    const { target } = render(ChatPage, {});
    await pick(target, "GLM 5.3");
    expect(sent("set_settings")).toEqual([]);
  });

  it("is a new chat's alone while the settings fix their model", async () => {
    views.settings = { ...settings(null), model_fixed: true };
    const { target, fill } = render(ChatPage, {});
    await pick(target, "GLM 5.3");
    expect(sent("set_settings")).toEqual([]);
    expect(picker(target).getAttribute("aria-label")).toBe("Model: GLM 5.3");

    // Its first message names it.
    fill(".composer textarea", "Hi");
    target.querySelector<HTMLFormElement>(".composer")!.requestSubmit();
    expect(sent("send")).toEqual([
      { kind: "send", chat: null, text: "Hi", model: GLM.id, attachments: [] },
    ]);
  });

  it("is a new chat's alone until the settings are read", async () => {
    const { target } = render(ChatPage, {});
    await pick(target, "GLM 5.3");
    expect(sent("set_settings")).toEqual([]);
    expect(picker(target).getAttribute("aria-label")).toBe("Model: GLM 5.3");
  });

  it("is an open chat's alone", async () => {
    views.settings = settings(null);
    views.chat = chat;
    const { target } = render(ChatPage, { routed: chat.id });
    await pick(target, "GLM 5.3");
    expect(sent("set_model")).toEqual([
      { kind: "set_model", chat: chat.id, model: GLM.id },
    ]);
    expect(sent("set_settings")).toEqual([]);
  });
});
