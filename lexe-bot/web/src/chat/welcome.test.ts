// @vitest-environment happy-dom
import { flushSync, tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ChatSummary,
  ChatView,
  Client,
  ConnectState,
  CreditsAction,
  HomeView,
  Intent,
  ModelView,
  SessionView,
  SettingsView,
  WhyOut,
} from "../../wasm/lexe_bot_wasm.js";
import { newBot } from "../bots/newBot.svelte";
import { forgetSignIns } from "../connections/signInTabs";
import { connect, views } from "../lib/views.svelte";
import { computerDeleted } from "../main/homes";
import {
  activePlan,
  creditSummary,
  creditsView,
  freeView,
} from "../test/credits";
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
  memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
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
    expect(text()).not.toContain("See plan");
    expect(target.querySelector("textarea")).toBeNull();

    views.credits = creditsView("no_plan");
    flushSync();
    expect(text()).toContain("You need a plan to start a chat.");
    expect(text()).toContain("See plan");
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

    views.credits = creditsView(null);
    flushSync();
    expect(target.querySelector("textarea")).not.toBeNull();
  });
});

describe("the free tier's limit, in the composer's place", () => {
  const LIMIT = "Out of credits. Today's credits are used up.";
  const out = (why: WhyOut, action: CreditsAction) =>
    creditsView(why, {
      summary: creditSummary({
        left: 0,
        standing: { kind: "out", why },
        action,
        plan: { kind: "free" },
        owed: 420,
        daily_credits: 100,
      }),
    });
  const left = creditsView(null, {
    summary: creditSummary({ left: 62, plan: { kind: "free" } }),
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
  const limit = (target: HTMLElement) => target.querySelector(".out");
  const controls = (target: HTMLElement) =>
    [...(limit(target)?.querySelectorAll(".credit-limit a") ?? [])].map((a) =>
      a.textContent?.trim(),
    );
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

  it("warns near the composer without disturbing a draft", () => {
    views.chat = chat;
    views.credits = left;
    const { target } = render(ChatPage, { routed: chat.id });
    const draft = target.querySelector("textarea")!;
    draft.focus();
    draft.value = "Go on";
    draft.dispatchEvent(new Event("input", { bubbles: true }));
    views.credits = creditsView(null, {
      summary: creditSummary({ left: 8, standing: { kind: "low" } }),
    });
    flushSync();
    const warning = () => target.querySelector(".foot .low");
    expect(warning()?.textContent).toBe("Only 8 credits left");
    expect(document.activeElement).toBe(draft);
    expect(draft.value).toBe("Go on");

    views.credits = left;
    flushSync();
    expect(warning()).toBeNull();
    expect(target.querySelector("textarea")).toBe(draft);
  });

  it("stands in a new chat's welcome, with nothing in the foot", () => {
    views.credits = out("day_spent", "see_plan");
    const { target } = render(ChatPage, {});
    expect(limit(target)?.classList.contains("welcome")).toBe(true);
    expect(limit(target)?.querySelector("p")?.getAttribute("role")).toBe(
      "status",
    );
    expect(limit(target)?.querySelector("p")?.textContent?.trim()).toBe(LIMIT);
    expect(controls(target)).toEqual(["See plan"]);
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
    views.credits = out("day_spent", "see_plan");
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

    views.credits = out("day_spent", "see_plan");
    flushSync();
    expect(target.querySelector("textarea")).toBeNull();
    const foot = target.querySelector(".foot.out");
    expect(foot?.querySelector("p")?.getAttribute("role")).toBe("status");
    expect(document.activeElement).toBe(foot?.querySelector("p"));
    expect(document.activeElement?.textContent?.trim()).toBe(LIMIT);
    expect(controls(target)).toEqual(["See plan"]);

    views.credits = left;
    flushSync();
    const box = target.querySelector<HTMLTextAreaElement>(".composer textarea");
    expect(box?.value).toBe("Plan a trip");
    expect(document.activeElement).toBe(box);
  });

  it("shows Stop beside it while the open chat's turn can stop", () => {
    views.chat = { ...chat, run: "thinking" };
    views.credits = out("day_spent", "see_plan");
    const { target } = render(ChatPage, { routed: chat.id });
    const stop = () =>
      limit(target)?.querySelector<HTMLElement>("[aria-label=Stop]");
    stop()?.click();
    expect(sent("stop")).toEqual([{ kind: "stop", chat: chat.id }]);

    views.chat = { ...chat, run: "stopping" };
    flushSync();
    expect(stop()).toBeNull();
  });

  const reasons = [
    ["day_spent", "see_plan", LIMIT, "See plan"],
    ["day_spent", "none", LIMIT, null],
    [
      "used_up",
      "buy_credits",
      "Out of credits. This week's credits are used up.",
      "Buy credits",
    ],
    [
      "below_zero",
      "buy_credits",
      "Your balance is 420 credits below zero.",
      "Buy credits",
    ],
    [
      "door",
      "add_email",
      "Add an email address to get 100 free credits each day.",
      "Add email",
    ],
    [
      "sign_in",
      "none",
      "Your free credits were paused while you were away.",
      null,
    ],
    ["no_plan", "see_plan", "You need a plan to start a chat.", "See plan"],
    ["lapsed", "review_payment", "Your plan has lapsed.", "Review payment"],
    ["ended", "see_plan", "Your plan has ended.", "See plan"],
    [
      "broken",
      "see_plan",
      "Your plan has ended and your cloud computer is gone.",
      "See plan",
    ],
    [
      "retrying",
      "review_payment",
      "Your plan is paused while Apple retries your payment.",
      "Review payment",
    ],
    [
      "computer_spent",
      "see_plan",
      "Your cloud computer is out of credits.",
      "See plan",
    ],
    [
      "unknown",
      "none",
      "Chat is unavailable because of a credit or plan problem.",
      null,
    ],
  ] as const;

  it.each(reasons)(
    "shows the sentence and action for %s / %s",
    (why, action, reason, label) => {
      views.credits = out(why, action);
      const { target } = render(ChatPage, {});
      expect(limit(target)?.querySelector("p")?.textContent?.trim()).toBe(
        reason,
      );
      expect(controls(target)).toEqual(label ? [label] : []);
      expect(target.querySelector("textarea")).toBeNull();
    },
  );

  it("keeps the composer available for an old fixture without a summary", () => {
    views.credits = creditsView(null, { summary: undefined });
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
    views.credits = out("day_spent", "see_plan");
    const { target, text } = render(ChatPage, {});
    expect(text()).toContain(halt.body);
    expect(limit(target)).toBeNull();
    expect(target.querySelector(".foot")).toBeNull();
  });
});

describe("Cloud's computer, its credits spent", () => {
  const GOES_ON =
    "Your cloud computer is out of credits. Chat can continue without it.";
  const STOPS = "Your cloud computer is out of credits.";
  const goesOn = (offersPlan: boolean) =>
    creditsView(null, {
      summary: creditSummary({
        plan: { kind: "free" },
        action: offersPlan ? "see_plan" : "none",
        computer_spent: true,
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
    expect(plan(target)).toEqual([["See plan", false]]);
    expect(box(target)).not.toBeNull();
  });

  it("says so above an open chat's box, the plan outlined", () => {
    views.chat = chat;
    views.credits = goesOn(true);
    const { target } = render(ChatPage, { routed: chat.id });
    const spent = target.querySelector(".foot .spent");
    expect(spent?.getAttribute("role")).toBe("status");
    expect(spent?.querySelector("p")?.textContent).toBe(GOES_ON);
    expect(plan(target)).toEqual([["See plan", true]]);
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
    views.credits = creditsView("computer_spent");
    const { target } = render(ChatPage, {});
    const why = () =>
      target.querySelector(".credit-limit p")?.textContent?.trim();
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

  it("keeps the deleted computer notice with the credit notice", () => {
    views.homes = [gone];
    views.credits = creditsView("no_plan");
    const { target } = render(ChatPage, {});
    const lead = () =>
      [...target.querySelectorAll(".welcome p")].map((p) =>
        p.textContent?.trim(),
      );
    expect(lead()).toEqual([
      computerDeleted(gone),
      "You need a plan to start a chat.",
    ]);

    views.credits = creditsView("lapsed");
    flushSync();
    expect(lead()).toEqual([computerDeleted(gone), "Your plan has lapsed."]);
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
    expect(lead()).toBeUndefined();
    expect(target.querySelector(".credit-limit p")?.textContent?.trim()).toBe(
      "Out of credits. This week's credits are used up.",
    );
  });
});

describe("a new chat's words, as its home's view gives them", () => {
  const opening: HomeView["new_chat"] = {
    kind: "opening",
    greeting: "Hi Sam, I'm your agent. Nice to meet you.",
    paragraphs: [
      "I have a computer of my own.",
      "What would you rather not do yourself?",
    ],
    tasks: ["Compare robot vacuums", "Help me understand my blood tests"],
    connect: "Or connect your mail.",
  };
  const drawn = {
    home: cloud.id,
    greeting: opening.greeting,
    paragraphs: opening.paragraphs,
  };
  const sent: Intent[] = [];

  beforeEach(() => {
    const dispatch = (intent: Intent) => sent.push(intent);
    connect({ subscribe() {}, dispatch } as unknown as Client);
    // The sign-in's tab is `signIn`'s to test: here the browser blocks it.
    vi.spyOn(window, "open").mockReturnValue(null);
    views.credits = creditsView(null);
  });
  afterEach(() => {
    forgetSignIns();
    sent.length = 0;
    vi.restoreAllMocks();
  });

  const chips = (target: HTMLElement) =>
    [...target.querySelectorAll(".suggestions button")].map((b) =>
      b.textContent?.trim(),
    );

  it("suggests the plain page's words, under its lead", () => {
    const suggestions = [
      "What needs my reply in this week's mail?",
      "Help me log my mood every night",
    ];
    views.homes = [{ ...cloud, new_chat: { kind: "plain", suggestions } }];
    const { target, text } = render(ChatPage, {});
    expect(target.querySelector("h2")?.textContent).toBe("What should we do?");
    expect(text()).toContain("Only you can read your chats and files.");
    expect(chips(target)).toEqual(suggestions);
  });

  it("draws the opening as the agent's, and sends a task as it reads", () => {
    views.homes = [{ ...cloud, new_chat: opening }];
    const { target, text, control } = render(ChatPage, {});
    const heading = target.querySelector("h2");
    expect(heading?.textContent?.trim()).toBe(opening.greeting);
    expect(heading?.querySelector("svg")).not.toBeNull();
    const paragraphs = target.querySelectorAll(".opening p");
    expect([...paragraphs].map((p) => p.textContent)).toEqual(
      opening.paragraphs,
    );
    // The opening says what the lead would.
    expect(text()).not.toContain("Only you can read your chats and files.");
    expect(chips(target)).toEqual(opening.tasks);

    control(opening.tasks[1]).click();
    expect(sent).toEqual([
      {
        kind: "send_from_opening",
        opening: drawn,
        text: opening.tasks[1],
        model: null,
        names_effort: false,
      },
    ]);
  });

  it("waits, quiet, while the sync can't yet say it is the first chat", () => {
    views.homes = [{ ...cloud, new_chat: { kind: "waiting" } }];
    const { target, text } = render(ChatPage, {});
    const busy = () => target.querySelector("[aria-busy=true]");
    expect(busy()?.textContent?.trim()).toBe("Loading");
    expect(target.querySelector("h2")).toBeNull();
    const box = target.querySelector("textarea")!;
    box.value = "Hi";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    expect(sent).toContainEqual(
      expect.objectContaining({ kind: "send", text: "Hi" }),
    );

    views.homes = [{ ...cloud, new_chat: opening }];
    flushSync();
    expect(busy()).toBeNull();
    expect(text()).toContain(opening.greeting);
  });

  it("is the bot's page for a chat started as a bot, never the opening", () => {
    views.homes = [{ ...cloud, new_chat: opening }];
    newBot.bot = { name: "Shopper", ghost: { color: "lime", shape: "round" } };
    try {
      const { target, text } = render(ChatPage, {});
      expect(target.querySelector("h2")?.textContent).toBe(
        "What should we do?",
      );
      expect(target.querySelector(".opening")).toBeNull();
      expect(text()).not.toContain("Or connect your mail.");
      expect(chips(target)).toEqual([]);
    } finally {
      newBot.bot = null;
    }
  });

  const canMail: HomeView["connect"]["can"] = {
    kind: "ready",
    providers: [{ provider: "google", grants: ["mail"] }],
  };

  function calendar(state: ConnectState | null): HomeView {
    return {
      ...cloud,
      new_chat: opening,
      connect: {
        can: canMail,
        listed: null,
        flow: state && {
          provider: "google",
          grants: ["calendar"],
          connector: null,
          pasted: false,
          state,
        },
      },
    };
  }

  it("a completed Calendar flow still needs the mail invitation", () => {
    views.homes = [calendar({ kind: "connected" })];
    const { target, click } = render(ChatPage, {});
    expect(target.querySelector(".provider")).toBeNull();
    click("Or connect your mail.");
    click("Connect");
    click("Agree and continue");
    expect(window.open).toHaveBeenCalledExactlyOnceWith(
      "about:blank",
      "_blank",
    );
    expect(sent).toEqual([
      {
        kind: "connect",
        home: cloud.id,
        provider: "google",
        grants: ["mail"],
        opening: drawn,
      },
    ]);
    expect(document.activeElement).toBe(target.querySelector(".steps .status"));
  });

  it("keeps the chosen mail step when the earlier error clears", () => {
    const error = { kind: "other", message: "Google is down" } as const;
    views.homes = [calendar({ kind: "failed", error })];
    const { target, click } = render(ChatPage, {});
    expect(target.querySelector(".provider")).toBeNull();
    click("Or connect your mail.");
    click("Connect");
    expect(sent).toEqual([{ kind: "dismiss_connection", home: cloud.id }]);
    views.homes = [calendar(null)];
    flushSync();
    click("Agree and continue");
    expect(sent.at(-1)).toMatchObject({ kind: "connect", opening: drawn });
  });

  it("keeps Cancel while Calendar connects, then returns to the invitation", () => {
    views.homes = [calendar({ kind: "starting" })];
    const { target, text, click } = render(ChatPage, {});
    expect(text()).toContain("Opening the sign-in…");
    click("Cancel");
    expect(sent).toEqual([{ kind: "dismiss_connection", home: cloud.id }]);
    views.homes = [calendar({ kind: "connected" })];
    flushSync();
    expect(target.querySelector(".provider")).toBeNull();
    expect(text()).toContain("Or connect your mail.");
  });

  it("returns focus from Cancel to the mail invitation without opening it", async () => {
    views.homes = [calendar({ kind: "starting" })];
    const { target, control } = render(ChatPage, {});
    const cancel = control("Cancel");
    cancel.focus();
    cancel.click();
    expect(sent).toEqual([{ kind: "dismiss_connection", home: cloud.id }]);
    views.homes = [calendar(null)];
    flushSync();
    await tick();
    expect(document.activeElement).toBe(control("Or connect your mail."));
    expect(target.querySelector(".provider")).toBeNull();
  });

  it("leaves focus where it moved after Cancel", async () => {
    views.homes = [calendar({ kind: "starting" })];
    const { target, control } = render(ChatPage, {});
    const cancel = control("Cancel");
    cancel.focus();
    cancel.click();
    const box = target.querySelector("textarea")!;
    box.focus();
    views.homes = [calendar(null)];
    flushSync();
    await tick();
    expect(document.activeElement).toBe(box);
  });

  it("returns focus from Cancel to the heading when mail is connected", async () => {
    views.homes = [calendar({ kind: "starting" })];
    const { target, control } = render(ChatPage, {});
    control("Cancel").focus();
    views.homes = [{ ...cloud, new_chat: { ...opening, connect: null } }];
    flushSync();
    await tick();
    expect(document.activeElement).toBe(target.querySelector(".opening h2"));
  });

  it("keeps neither the press nor the step on a different home or opening", () => {
    const home = calendar(null);
    views.homes = [home];
    const { target, click } = render(ChatPage, {});
    for (const next of [
      { ...home, id: "other" },
      { ...home, id: "other", new_chat: { ...opening, greeting: "Hi Jo" } },
    ]) {
      click("Or connect your mail.");
      click("Connect");
      views.homes = [next];
      flushSync();
      expect(target.querySelector(".connect")).toBeNull();
    }
    expect(sent).toEqual([]);
  });

  it("takes focus from the wait to a flow that starts", async () => {
    views.homes = [{ ...cloud, new_chat: opening }];
    const { target, click } = render(ChatPage, {});
    click("Or connect your mail.");
    views.homes = [calendar({ kind: "starting" })];
    flushSync();
    await tick();
    expect(document.activeElement).toBe(target.querySelector(".steps .status"));
  });

  it("leaves focus in the composer if it moved during the provider wait", async () => {
    views.homes = [{ ...cloud, new_chat: opening }];
    const { target, click } = render(ChatPage, {});
    click("Or connect your mail.");
    const box = target.querySelector("textarea")!;
    box.focus();
    views.homes = [calendar(null)];
    flushSync();
    await tick();
    expect(document.activeElement).toBe(box);
  });

  it("returns focus to the opening if the home cannot connect mail", async () => {
    views.homes = [{ ...cloud, new_chat: opening }];
    const { target, click } = render(ChatPage, {});
    click("Or connect your mail.");
    views.homes = [{ ...cloud, new_chat: { ...opening, connect: null } }];
    flushSync();
    await tick();
    expect(document.activeElement).toBe(target.querySelector(".opening h2"));
  });

  it("waits, once its quiet line is pressed, for what the home connects", async () => {
    views.homes = [{ ...cloud, new_chat: opening }];
    const { target, control } = render(ChatPage, {});
    control("Or connect your mail.").click();
    const waits = target.querySelector("[aria-busy=true]");
    expect(waits?.textContent?.trim()).toBe("Checking what you can connect…");
    expect(document.activeElement).toBe(waits);

    views.homes = [calendar(null)];
    flushSync();
    await tick();
    expect(document.activeElement).toBe(target.querySelector(".connect"));
    expect(target.querySelector("[aria-busy=true]")).toBeNull();
    const names = target.querySelectorAll(".provider .name");
    expect([...names].map((name) => name.textContent)).toEqual(["Google"]);
  });

  it("connects mail from its quiet line, for the first chat", () => {
    const can: HomeView["connect"]["can"] = {
      kind: "ready",
      providers: [
        { provider: "google", grants: ["mail", "calendar", "files"] },
        { provider: "dropbox", grants: ["files"] },
      ],
    };
    views.homes = [
      {
        ...cloud,
        connect: { can, flow: null, listed: null },
        new_chat: opening,
      },
    ];
    const { target, control } = render(ChatPage, {});
    control("Or connect your mail.").click();
    // The providers that connect mail, for mail alone.
    const names = target.querySelectorAll(".provider .name");
    expect([...names].map((name) => name.textContent)).toEqual(["Google"]);
    expect(document.activeElement?.classList).toContain("connect");
    control("Connect").click();
    flushSync();
    expect(target.querySelector(".grant .name")?.textContent).toBe("Mail");
    target
      .querySelector<HTMLInputElement>(".steps input[type=checkbox]")!
      .click();
    expect(sent).toEqual([]);
    control("Agree and continue").click();
    expect(window.open).not.toHaveBeenCalled();
    expect(sent).toEqual([
      {
        kind: "connect",
        home: "h",
        provider: "google",
        grants: ["mail"],
        opening: drawn,
      },
    ]);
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
  const plan = (free: boolean) =>
    creditsView(null, {
      plan: activePlan(JAN_5, { free }),
      summary: creditSummary({
        plan: free
          ? { kind: "complimentary", until: JAN_5, files_at: null }
          : { kind: "renews", at: JAN_5 },
      }),
    });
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
    views.credits = plan(true);
    const { target, text } = render(ChatPage, {});
    expect(text()).toMatch(/lexe\.bot is free for you until Jan 5\b/);

    views.chats = [chat];
    flushSync();
    expect(text()).not.toContain("is free for you");

    // A paid month says nothing of it.
    views.chats = [];
    views.credits = plan(false);
    flushSync();
    expect(text()).not.toContain("is free for you");
    expect(target.querySelector("h2")?.textContent).toBe("What should we do?");
  });

  it("waits, quiet, for a first sync to list the account's chats", () => {
    const session = (first_sync: boolean, kind: "connecting" | "live") =>
      ({
        kind: "ready",
        account: { sync: { state: { kind }, first_sync } },
      }) as SessionView;
    views.session = session(true, "connecting");
    views.homes = [cloud];
    views.credits = plan(true);
    const { target, text } = render(ChatPage, {});
    const busy = () => target.querySelector("[aria-busy=true]");
    expect(busy()?.textContent?.trim()).toBe("Loading");
    expect(text()).not.toContain("What should we do?");
    expect(text()).not.toContain("is free for you");
    // A message can be typed meanwhile.
    expect(target.querySelector("textarea")).not.toBeNull();

    views.session = session(false, "live");
    flushSync();
    expect(busy()).toBeNull();
    expect(text()).toContain("What should we do?");
    expect(text()).toMatch(/lexe\.bot is free for you until Jan 5\b/);
  });

  it("says it is ending in its last days, in place of that", () => {
    vi.setSystemTime(Date.UTC(2027, 0, 1, 12));
    views.homes = [cloud];
    views.credits = plan(true);
    const { text } = render(ChatPage, {});
    expect(text()).toContain(
      "Your free plan ends Jan 5. Add a payment method to keep the plan.",
    );
    expect(text()).not.toContain("is free for you");
  });
});

describe("a model or an effort picked in the composer", () => {
  const FLASH: ModelView = {
    id: "deepseek-v4-1-flash",
    name: "DeepSeek V4.1 Flash 1214",
    default: true,
    relative_cost: null,
    price: null,
    sees_images: true,
    with_plan: null,
    efforts: ["low", "high", "xhigh"],
    level: "tee",
  };
  const GLM: ModelView = { ...FLASH, id: "glm-5.3", name: "GLM 5.3" };
  /** FLASH, with fewer levels, and one of its own. */
  const KIMI: ModelView = {
    ...FLASH,
    id: "kimi-k3.1-pro",
    name: "Kimi K3.1 Pro",
    efforts: ["low", "max"],
  };
  const QWEN: ModelView = {
    ...FLASH,
    id: "qwen3.5-coder",
    name: "Qwen 3.5 Coder",
    efforts: [],
  };
  /**
   * The settings, read, naming `model` for new chats, with the rest they
   * need.
   */
  const settings = (model: string | null) =>
    ({
      model,
      model_fixed: false,
      new_chat_model: model ?? FLASH.id,
      effort_fixed: false,
      mode: "auto",
      send: { mode: "ask" },
      memory: false,
      verification: verificationView(),
      loading: false,
      pending: false,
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
    views.models = [FLASH, GLM, KIMI, QWEN];
  });
  afterEach(() => {
    views.models = [];
    views.settings = null;
  });

  /** The composer's model picker, its label naming the model shown. */
  const picker = (target: HTMLElement) =>
    target.querySelector<HTMLElement>(".composer [aria-label^='Model:']")!;

  /** The composer's effort picker, its label naming the effort shown. */
  const effortPicker = (target: HTMLElement) =>
    target.querySelector<HTMLElement>(
      ".composer [aria-label^='Reasoning effort']",
    );
  const shownEffort = (target: HTMLElement) =>
    effortPicker(target)?.getAttribute("aria-label");
  /** Whether the effort picker waits, and so can't be opened. */
  const effortWaits = (target: HTMLElement) =>
    effortPicker(target)?.getAttribute("aria-busy") === "true";
  /** Clicks the effort picker, and tells whether its menu is then open. */
  function pressEffort(target: HTMLElement) {
    effortPicker(target)!.click();
    flushSync();
    const open = document.querySelector("[role=menu]") !== null;
    // Closed again, for the next step.
    if (open) effortPicker(target)!.click();
    flushSync();
    return open;
  }

  /** Picks the row named `name` in the model's picker, or in `trigger`'s. */
  async function pick(
    target: HTMLElement,
    name: string,
    trigger = picker(target),
  ) {
    trigger.click();
    flushSync();
    const row = () =>
      [...document.querySelectorAll<HTMLElement>("[role=menuitemradio]")].find(
        (r) => r.querySelector(".name")?.textContent === name,
      );
    await vi.waitFor(() => expect(row()).toBeDefined());
    row()!.click();
    flushSync();
  }

  function free() {
    views.credits = creditsView(null, { free: freeView("Free") });
    views.settings = { ...settings(GLM.id), new_chat_model: FLASH.id };
    views.models = [FLASH, { ...GLM, with_plan: "With a plan" }];
  }

  it.each([true, false])(
    "reselects Free for one chat without changing Last used (single model: %s)",
    async (single) => {
      free();
      if (single) views.models = [FLASH];
      const { target, fill, submit } = render(ChatPage, {});
      await pick(target, FLASH.name);
      expect(sent("send")).toEqual([]);
      fill(".composer textarea", "Hi");
      submit();
      expect(sent("send")).toEqual([
        {
          kind: "send",
          chat: null,
          text: "Hi",
          model: FLASH.id,
          names_effort: true,
          attachments: [],
        },
      ]);
      expect(sent("set_settings")).toEqual([]);
    },
  );

  it("on Free, explicitly repins only the open chat, without resending", async () => {
    free();
    views.chat = { ...chat, model: FLASH.id };
    const { target } = render(ChatPage, { routed: chat.id });
    await pick(target, FLASH.name);
    expect(sent("set_model")).toEqual([
      { kind: "set_model", chat: chat.id, model: FLASH.id },
    ]);
    expect(sent("send")).toEqual([]);
    expect(sent("set_settings")).toEqual([]);
  });

  it("keeps a draft's pick until the person chooses Free for an opening task", async () => {
    views.settings = settings(GLM.id);
    const opening: HomeView["new_chat"] = {
      kind: "opening",
      greeting: "Hello",
      paragraphs: ["Hi"],
      tasks: ["Plan a trip"],
      connect: null,
    };
    views.homes = [{ ...cloud, new_chat: opening }];
    const { target, click } = render(ChatPage, {});
    await pick(target, GLM.name);
    free();
    flushSync();
    expect(picker(target).textContent).toContain(GLM.name);
    await pick(target, FLASH.name);
    click("Plan a trip");
    expect(sent("send_from_opening")).toMatchObject([
      { text: "Plan a trip", model: FLASH.id, opening: { home: cloud.id } },
    ]);
    expect(sent("set_settings")).toEqual([]);
  });

  it("does not pick the displayed Free model automatically", () => {
    free();
    const { fill, submit } = render(ChatPage, {});
    fill(".composer textarea", "Hi");
    submit();
    expect(sent("send")).toMatchObject([{ model: null }]);
    expect(sent("set_settings")).toEqual([]);
  });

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
      {
        kind: "send",
        chat: null,
        text: "Hi",
        model: GLM.id,
        names_effort: true,
        attachments: [],
      },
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

  const pickEffort = (target: HTMLElement, name: string) =>
    pick(target, name, effortPicker(target)!);
  /** Sends "Hi" from the composer. */
  function sendHi({ target, fill }: ReturnType<typeof render>) {
    fill(".composer textarea", "Hi");
    target.querySelector<HTMLFormElement>(".composer")!.requestSubmit();
  }

  it("sets an effort for an open chat alone, Default as null", async () => {
    views.settings = settings(null);
    views.chat = { ...chat, model: FLASH.id, effort: "low" };
    const { target } = render(ChatPage, { routed: chat.id });
    expect(shownEffort(target)).toBe("Reasoning effort: Low");
    await pickEffort(target, "High");
    // It changes once the chat does.
    expect(shownEffort(target)).toBe("Reasoning effort: Low");
    await pickEffort(target, "Default");
    expect(sent("set_effort")).toEqual([
      { kind: "set_effort", chat: chat.id, effort: "high" },
      { kind: "set_effort", chat: chat.id, effort: null },
    ]);
    expect(sent("set_new_chat_effort")).toEqual([]);
  });

  it("sets an effort for a new chat and the settings, whose model is fixed", async () => {
    views.settings = { ...settings(null), model_fixed: true };
    const page = render(ChatPage, {});
    await pickEffort(page.target, "High");
    expect(sent("set_new_chat_effort")).toEqual([
      { kind: "set_new_chat_effort", effort: "high" },
    ]);
    // It shows at once, before the settings come back.
    expect(shownEffort(page.target)).toBe("Reasoning effort: High");
    sendHi(page);
    expect(sent("send")).toMatchObject([{ text: "Hi", effort: "high" }]);
  });

  it("clears the settings' effort by Default, and sends none", async () => {
    views.settings = { ...settings(null), effort: "high" };
    const page = render(ChatPage, {});
    expect(shownEffort(page.target)).toBe("Reasoning effort: High");
    await pickEffort(page.target, "Default");
    expect(sent("set_new_chat_effort")).toEqual([
      { kind: "set_new_chat_effort", effort: null },
    ]);
    expect(shownEffort(page.target)).toBe("Reasoning effort: Default");
    sendHi(page);
    // None, which it names: the model's default.
    const [send] = sent("send");
    expect(send).toMatchObject({ text: "Hi", names_effort: true });
    expect((send as { effort?: string | null }).effort).toBeUndefined();
  });

  it("leaves it to the core whether a pick changes the settings", async () => {
    views.settings = { ...settings(null), effort: "high" };
    const { target } = render(ChatPage, {});
    await pickEffort(target, "High");
    expect(sent("set_new_chat_effort")).toEqual([
      { kind: "set_new_chat_effort", effort: "high" },
    ]);
  });

  it("is a new chat's alone while the settings fix their effort", async () => {
    views.settings = { ...settings(null), effort: "high", effort_fixed: true };
    const page = render(ChatPage, {});
    expect(shownEffort(page.target)).toBe("Reasoning effort: High");
    await pickEffort(page.target, "Low");
    // The core keeps the settings as they are.
    expect(sent("set_new_chat_effort")).toEqual([
      { kind: "set_new_chat_effort", effort: "low" },
    ]);
    expect(shownEffort(page.target)).toBe("Reasoning effort: Low");
    sendHi(page);
    expect(sent("send")).toMatchObject([{ text: "Hi", effort: "low" }]);
  });

  it("starts a new chat on the settings' effort, with none picked", () => {
    views.settings = { ...settings(null), effort: "high" };
    const page = render(ChatPage, {});
    expect(shownEffort(page.target)).toBe("Reasoning effort: High");
    sendHi(page);
    expect(sent("send")).toMatchObject([
      { text: "Hi", effort: "high", names_effort: true },
    ]);
  });

  it("starts a new chat on no effort where the model lacks the settings'", () => {
    views.settings = { ...settings(KIMI.id), effort: "high" };
    const page = render(ChatPage, {});
    expect(shownEffort(page.target)).toBe("Reasoning effort: Default");
    sendHi(page);
    const [send] = sent("send") as { effort?: string | null }[];
    expect(send.effort).toBeUndefined();
    expect(send).toMatchObject({ names_effort: true });
  });

  it("names no effort, and can't be opened, until the settings are read", () => {
    views.settings = { ...settings(null), effort: "high", loading: true };
    const page = render(ChatPage, {});
    expect(shownEffort(page.target)).toBe("Reasoning effort");
    expect(effortWaits(page.target)).toBe(true);
    expect(pressEffort(page.target)).toBe(false);
    // A message sent meanwhile names none: its home goes by the settings.
    sendHi(page);
    const [send] = sent("send") as { effort?: string | null }[];
    expect(send.effort).toBeUndefined();
    expect(send).toMatchObject({ names_effort: false });

    views.settings = { ...settings(null), effort: "low" };
    flushSync();
    expect(shownEffort(page.target)).toBe("Reasoning effort: Low");
    expect(effortWaits(page.target)).toBe(false);
    expect(pressEffort(page.target)).toBe(true);
  });

  it("waits, naming the pick, while a change of the settings is on its way", async () => {
    views.settings = settings(null);
    const page = render(ChatPage, {});
    await pickEffort(page.target, "High");
    // The core's answer: the change is kept, and on its way.
    views.settings = { ...settings(null), effort: "high", pending: true };
    flushSync();
    expect(shownEffort(page.target)).toBe("Reasoning effort: High");
    expect(effortWaits(page.target)).toBe(true);
    expect(pressEffort(page.target)).toBe(false);
    // It starts a chat meanwhile as it will once written.
    sendHi(page);
    expect(sent("send")).toMatchObject([
      { text: "Hi", effort: "high", names_effort: true },
    ]);

    views.settings = { ...settings(null), effort: "high" };
    flushSync();
    expect(shownEffort(page.target)).toBe("Reasoning effort: High");
    expect(effortWaits(page.target)).toBe(false);
    expect(pressEffort(page.target)).toBe(true);
  });

  it("waits in an open chat, naming the effort asked for, until its home answers", () => {
    views.settings = { ...settings(null), pending: true };
    const open = { ...chat, model: FLASH.id, effort: "low" };
    views.chat = open;
    const { target } = render(ChatPage, { routed: chat.id });
    // A change of the settings on its way is a new chat's wait alone.
    expect(shownEffort(target)).toBe("Reasoning effort: Low");
    expect(effortWaits(target)).toBe(false);

    views.chat = { ...open, asked_effort: { effort: "high" } };
    flushSync();
    expect(shownEffort(target)).toBe("Reasoning effort: High");
    expect(effortWaits(target)).toBe(true);
    expect(pressEffort(target)).toBe(false);

    // Refused: the chat's own again.
    views.chat = { ...open, asked_effort: null };
    flushSync();
    expect(shownEffort(target)).toBe("Reasoning effort: Low");
    expect(effortWaits(target)).toBe(false);
    expect(pressEffort(target)).toBe(true);

    // Default asked for is named too.
    views.chat = { ...open, asked_effort: { effort: null } };
    flushSync();
    expect(shownEffort(target)).toBe("Reasoning effort: Default");
    expect(effortWaits(target)).toBe(true);
  });

  it("shows Default on a model that lacks the effort, until one takes it", async () => {
    views.settings = settings(null);
    const { target } = render(ChatPage, {});
    await pickEffort(target, "High");
    await pick(target, "Kimi K3.1 Pro");
    expect(shownEffort(target)).toBe("Reasoning effort: Default");
    await pick(target, "GLM 5.3");
    expect(shownEffort(target)).toBe("Reasoning effort: High");
  });

  it("offers no effort on a model that takes none", async () => {
    views.settings = settings(QWEN.id);
    const { target } = render(ChatPage, {});
    expect(picker(target)).not.toBeNull();
    expect(effortPicker(target)).toBeNull();
  });

  it("offers no effort on a home that sets none", async () => {
    views.settings = settings(null);
    const { target } = render(ChatPage, {});
    expect(effortPicker(target)).not.toBeNull();
    views.homes = [{ ...cloud, lacks_effort: true }];
    flushSync();
    expect(picker(target)).not.toBeNull();
    expect(effortPicker(target)).toBeNull();
  });
});
