// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  BotView,
  ChatSummary,
  Client,
  HomeView,
  RoutineView,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { deleteChat } from "../lib/actions";
import { connect, views } from "../lib/views.svelte";
import { stateLine } from "../routines/state";
import { render } from "../test/mount.svelte";
import BotPage from "./BotPage.svelte";
import BotsPage from "./BotsPage.svelte";
import {
  botsOf,
  chatAgainLine,
  lastRun,
  looseRoutines,
  routineLine,
  routinesDeleted,
} from "./bots";
import { endBot, makeBot } from "./makeBot";

const sent: Record<string, unknown>[] = [];
connect({
  subscribe() {},
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);

const bot = (change: Partial<BotView> = {}): BotView => ({
  color: "lime",
  shape: "round",
  since: Date.UTC(2026, 11, 12, 12),
  pin: null,
  pending: false,
  ...change,
});

const summary = (
  id: string,
  title: string,
  botView: BotView | null = null,
): ChatSummary => ({
  id,
  home: "cloud",
  title,
  updated_at: 0,
  run: "idle",
  pending: false,
  held: true,
  unread: false,
  bot: botView,
  level: null,
});

function routine(change: Partial<RoutineView> = {}): RoutineView {
  return {
    id: "r",
    home: "cloud",
    schedule: { kind: "cron", expr: "0 8 * * *", tz: "UTC" },
    prompt: "Check the price",
    name: null,
    posts: { kind: "fresh" },
    chat_deleted: false,
    chat: null,
    enabled: true,
    done: false,
    auto: false,
    pending: false,
    running: false,
    last_run: null,
    waiting: null,
    missed: null,
    waits_for_device: false,
    ...change,
  };
}

describe("bots", () => {
  it("are the chats that are bots, in the chats' order", () => {
    const chats = [
      summary("a", "Shopper", bot({ pin: 2 })),
      summary("b", "Lisbon in March"),
      summary("c", "Plant care", bot()),
    ];
    expect(botsOf(chats).map((chat) => chat.title)).toEqual([
      "Shopper",
      "Plant care",
    ]);
  });

  it("leave out the routines that post in no bot", () => {
    const chats = [summary("a", "Shopper", bot()), summary("b", "Notes")];
    const routines = [
      routine({ id: "in", posts: { kind: "chat", id: "a" } }),
      routine({ id: "chat", posts: { kind: "chat", id: "b" } }),
      routine({ id: "new" }),
    ];
    expect(looseRoutines(routines, chats).map((r) => r.id)).toEqual([
      "chat",
      "new",
    ]);
  });

  it("say what a routine did last", () => {
    const now = Date.UTC(2026, 11, 21, 12);
    expect(lastRun(routine(), now)).toBe("Hasn't run yet");
    expect(lastRun(routine({ last_run: now - 60_000 }), now)).toMatch(
      /^Last ran \d+:\d\d/,
    );
    expect(lastRun(routine({ enabled: false }), now)).toBe(
      "Off, hasn't run yet",
    );
  });

  it("say a run that waits or was missed as the Routines page does", () => {
    const now = Date.UTC(2026, 11, 21, 12);
    const since = now - 60_000;
    const waits = routine({ last_run: since, waiting: { chat: "a", since } });
    const line = stateLine({ kind: "waiting", chat: "a", since }, "", now);
    expect(line).toMatch(/^Waiting for you since /);
    expect(routineLine(waits, now)).toEqual({ line, waitsIn: "a" });

    const missed = { kind: "wont_run", at: since } as const;
    expect(routineLine(routine({ missed }), now)).toEqual({
      line: stateLine({ kind: "missed", missed }, "", now),
      waitsIn: null,
    });
    expect(routineLine(routine(), now)).toEqual({
      line: "Hasn't run yet",
      waitsIn: null,
    });
  });
});

describe("the Bots page", () => {
  afterEach(() => {
    views.chats = [];
    views.routines = [];
  });

  it("links a routine that waits to the chat it waits in", () => {
    const since = Date.now() - 60_000;
    views.chats = [summary("a", "Shopper", bot())];
    views.routines = [
      routine({
        id: "1",
        posts: { kind: "chat", id: "a" },
        name: "Prices",
        waiting: { chat: "a", since },
      }),
      routine({
        id: "2",
        posts: { kind: "chat", id: "a" },
        name: "Sale",
        missed: { kind: "wont_run", at: since },
      }),
    ];
    const { target } = render(BotsPage, {});
    const row = target.querySelector("ul[aria-label='Your bots'] li")!;
    const links = [...row.querySelectorAll("a")];
    expect(links.map((a) => a.getAttribute("href"))).toEqual([
      "/bot/a",
      "/chat/a",
    ]);
    expect(links[1].textContent?.trim()).toMatch(/^Waiting for you since /);
    const lines = [...row.querySelectorAll(".routine")].map((r) =>
      r.textContent?.replace(/\s+/g, " ").trim(),
    );
    expect(lines[0]).toMatch(/^Prices Waiting for you since /);
    expect(lines[1]).toMatch(/^Sale Missed .*\. The routine won't run\.$/);
  });

  it("with no bots is the routines' page", () => {
    views.chats = [summary("a", "Notes")];
    views.routines = [
      routine({ posts: { kind: "chat", id: "a" }, name: "Prices" }),
    ];
    const { target, lines } = render(BotsPage, {});
    expect(target.querySelector("h1")?.textContent).toBe("Routines");
    const list = target.querySelector("ul[aria-label='Your routines']");
    expect(list?.querySelector(".title")?.textContent).toBe("Prices");
    expect(lines().at(-1)).toBe(
      "Make a chat a bot from its menu, and its routines run there.",
    );
    expect(target.textContent).not.toContain("Not in a bot yet");
    expect(target.textContent).not.toContain("No bots yet");
  });

  it("says how a chat becomes a bot, and where other routines run", () => {
    views.chats = [summary("a", "Notes")];
    views.routines = [];
    expect(render(BotsPage, {}).lines()).toContain(
      "No bots yet. Make one with New bot, or make a chat a bot from its menu.",
    );

    views.chats = [summary("a", "Notes"), summary("b", "Shopper", bot())];
    views.routines = [
      routine({ posts: { kind: "chat", id: "a" }, name: "Prices" }),
    ];
    const { text, lines } = render(BotsPage, {});
    expect(text()).toContain("Not in a bot yet");
    expect(lines()).toContain("These routines run as before, in no bot.");
  });
});

describe("a bot's end", () => {
  afterEach(() => {
    sent.length = 0;
    views.bots = null;
    views.chats = [];
    views.routines = [];
  });

  it("keeps the conversation, and says which routines are deleted", () => {
    expect(chatAgainLine(0)).toBe("Keeps the conversation.");
    expect(chatAgainLine(1)).toBe(
      "Keeps the conversation and deletes its routine.",
    );
    expect(chatAgainLine(3)).toBe(
      "Keeps the conversation and deletes its 3 routines.",
    );
    expect(routinesDeleted(0)).toBeNull();
    expect(routinesDeleted(1)).toBe("Its routine is deleted too.");
    expect(routinesDeleted(3)).toBe("Its 3 routines are deleted too.");
  });

  it("by its delete says which routines are deleted", async () => {
    views.bots = {
      offered_colors: ["lime"],
      offered_shapes: ["round"],
      free_ghost: { color: "lime", shape: "round" },
      max_name_chars: 60,
    };
    views.chats = [summary("a", "Shopper", bot())];
    views.routines = [
      routine({ id: "1", posts: { kind: "chat", id: "a" } }),
      routine({ id: "2", posts: { kind: "chat", id: "a" } }),
    ];
    const answered = deleteChat(views.chats[0]);
    flushSync();
    expect(document.querySelector("dialog h2")?.textContent).toBe(
      "Delete “Shopper”?",
    );
    expect(document.querySelector("dialog p")?.textContent).toMatch(
      /^The chat is .* Its 2 routines are deleted too\.$/,
    );
    document.querySelector<HTMLElement>("dialog .ghost")?.click();
    await answered;
    expect(sent).toEqual([]);
  });

  it("with the switch off, by its delete names no routines", async () => {
    views.chats = [summary("a", "Shopper", bot())];
    views.routines = [routine({ posts: { kind: "chat", id: "a" } })];
    const answered = deleteChat(views.chats[0]);
    flushSync();
    const body = document.querySelector("dialog p")?.textContent;
    expect(body).toMatch(/^The chat is /);
    expect(body).not.toMatch(/routine/i);
    document.querySelector<HTMLElement>("dialog .ghost")?.click();
    await answered;
  });

  it("sends nothing when Escape closes its dialog", async () => {
    views.bots = {
      offered_colors: ["lime"],
      offered_shapes: ["round"],
      free_ghost: { color: "lime", shape: "round" },
      max_name_chars: 60,
    };
    views.chats = [summary("a", "Shopper", bot()), summary("b", "Notes")];
    views.routines = [routine({ posts: { kind: "chat", id: "a" } })];
    // Escape cancels the dialog, which then closes unless the cancel is
    // prevented, as a browser does.
    const pressEscape = () => {
      const dialog = document.querySelector("dialog")!;
      const cancel = new Event("cancel", { cancelable: true });
      dialog.dispatchEvent(cancel);
      if (!cancel.defaultPrevented) dialog.close();
    };

    const made = makeBot(views.chats[1]);
    flushSync();
    const name = document.querySelector<HTMLInputElement>("dialog input")!;
    name.value = "Groceries";
    name.dispatchEvent(new Event("input", { bubbles: true }));
    pressEscape();
    expect(await made).toBe(false);

    const ended = endBot(views.chats[0]);
    flushSync();
    expect(document.querySelector("dialog h2")?.textContent).toBe(
      "Make “Shopper” a chat again?",
    );
    pressEscape();
    await ended;
    expect(sent).toEqual([]);
  });
});

describe("a bot's page", () => {
  beforeEach(() => {
    const state = { kind: "asleep" };
    const cloud = { id: "cloud", name: "Cloud", selected: true, state };
    views.homes = [cloud] as HomeView[];
  });
  afterEach(() => {
    sent.length = 0;
    views.chats = [];
    views.routines = [];
  });

  it("says a routine on Free waits for a device", () => {
    views.chats = [summary("a", "Shopper", bot())];
    views.routines = [
      routine({ posts: { kind: "chat", id: "a" }, waits_for_device: true }),
    ];
    const { lines } = render(BotPage, { chat: "a" });
    expect(lines()).toContain(
      "Cloud can't start on its own yet, so the routine waits for one of " +
        "your devices.",
    );
  });

  it("asks for what changes alone", () => {
    views.bots = {
      offered_colors: ["lime"],
      offered_shapes: ["round", "tall"],
      free_ghost: { color: "lime", shape: "round" },
      max_name_chars: 60,
    };
    views.chats = [summary("a", "Shopper", bot())];
    const { target, click, leave } = render(BotPage, { chat: "a" });
    click("Pin to top");
    flushSync();

    // A name, which the chat's rename asks for.
    target.querySelector<HTMLElement>("[aria-label='Rename bot']")?.click();
    flushSync();
    const rename = target.querySelector<HTMLInputElement>("input.rename")!;
    rename.value = "Groceries";
    const enter = { key: "Enter", bubbles: true };
    rename.dispatchEvent(new KeyboardEvent("keydown", enter));
    flushSync();

    // A shape, picked alone and asked for as the page goes.
    target.querySelector<HTMLInputElement>("[aria-label='Tall']")?.click();
    flushSync();
    leave();

    const kept = { kind: "set_bot", chat: "a", name: null, color: null };
    expect(sent).toEqual([
      { ...kept, shape: null, pin: true },
      { kind: "rename", chat: "a", title: "Groceries" },
      { ...kept, shape: "tall", pin: null },
    ]);
    views.bots = null;
  });

  it("takes as long a name as a bot's holds", async () => {
    views.bots = {
      offered_colors: ["lime"],
      offered_shapes: ["round"],
      free_ghost: { color: "lime", shape: "round" },
      max_name_chars: 60,
    };
    views.chats = [summary("a", "Shopper", bot()), summary("b", "Notes")];
    const { target } = render(BotPage, { chat: "a" });
    target.querySelector<HTMLElement>("[aria-label='Rename bot']")?.click();
    flushSync();
    const rename = target.querySelector("input.rename");
    expect(rename?.getAttribute("maxlength")).toBe("60");
    expect(rename?.getAttribute("aria-label")).toBe("Bot's name");

    const made = makeBot(views.chats[1]);
    flushSync();
    const name = document.querySelector("dialog input:not([type])");
    expect(name?.getAttribute("maxlength")).toBe("60");
    const buttons = document.querySelectorAll<HTMLElement>("dialog button");
    [...buttons].find((b) => b.textContent?.trim() === "Cancel")?.click();
    expect(await made).toBe(false);
    expect(sent).toEqual([]);
    views.bots = null;
  });

  it("waits for the sync before it says a bot is gone", () => {
    const session = (kind: "connecting" | "live") =>
      ({
        kind: "ready",
        account: { sync: { state: { kind }, first_sync: false } },
      }) as SessionView;
    views.session = session("connecting");
    const { text } = render(BotPage, { chat: "a" });
    expect(text()).toBe("Loading…");

    views.session = session("live");
    flushSync();
    expect(text()).toBe("This bot isn't here. It may be deleted.");
    views.session = null;
  });

  it("asks for the ghost once the picks settle, or as the page goes", () => {
    vi.useFakeTimers();
    views.bots = {
      offered_colors: ["lime", "sky", "pink"],
      offered_shapes: ["round", "tall"],
      free_ghost: { color: "lime", shape: "round" },
      max_name_chars: 60,
    };
    views.chats = [summary("a", "Shopper", bot())];
    const { target, leave } = render(BotPage, { chat: "a" });
    const pick = (name: string) => {
      target.querySelector<HTMLInputElement>(`[aria-label='${name}']`)?.click();
      flushSync();
    };
    const asked = (color: string | null, shape: string | null) => ({
      kind: "set_bot",
      chat: "a",
      name: null,
      color,
      shape,
      pin: null,
    });
    pick("Sky");
    pick("Tall");
    vi.advanceTimersByTime(599);
    expect(sent).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(sent).toEqual([asked("sky", "tall")]);

    pick("Pink");
    leave();
    expect(sent).toEqual([asked("sky", "tall"), asked("pink", null)]);
    vi.useRealTimers();
    views.bots = null;
  });

  it("says a change waits for the bot's home", () => {
    views.chats = [summary("a", "Shopper", bot({ pending: true }))];
    const { lines } = render(BotPage, { chat: "a" });
    expect(lines()).toContain("Not saved yet. Waiting for Cloud.");
  });

  it("says a chat isn't a bot", () => {
    views.chats = [summary("b", "Notes")];
    const { text } = render(BotPage, { chat: "b" });
    expect(text()).toContain("This chat isn't a bot.");
  });
});
