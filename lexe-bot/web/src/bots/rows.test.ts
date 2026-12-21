// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  BotsView,
  BotView,
  ChatSummary,
  Client,
} from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import Sidebar from "../main/Sidebar.svelte";
import { render } from "../test/mount.svelte";
import { moved } from "./bots";
import { newBot } from "./newBot.svelte";

const sent: Record<string, unknown>[] = [];
connect({
  subscribe() {},
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);

const BOTS: BotsView = {
  offered_colors: ["lime", "aqua"],
  offered_shapes: ["round", "tall"],
  free_ghost: { color: "aqua", shape: "tall" },
  max_name_chars: 60,
};

function chat(id: string, bot: Partial<BotView> | null = null): ChatSummary {
  return {
    id,
    home: "cloud",
    title: `Chat ${id}`,
    updated_at: 0,
    run: "idle",
    pending: false,
    held: true,
    unread: false,
    bot: bot && {
      color: "lime",
      shape: "round",
      since: 0,
      pin: null,
      pending: false,
      ...bot,
    },
    level: null,
  };
}

/** `e`'s words, each run of white space one space. */
const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();

afterEach(() => {
  sent.length = 0;
  views.chats = [];
  views.bots = null;
});

/**
 * The sidebar, its open chat `current`, on `page`: its rows' words, by list,
 * each current one marked `*`.
 */
function show(
  chats: ChatSummary[],
  current: string | null = null,
  page: "chat" | "bots" = "chat",
) {
  views.homes = [];
  views.chats = chats;
  const account = {
    number: "1234 567 894",
    email: null,
    sync: { state: { kind: "live" }, first_sync: false },
    model_consent: true,
  } as unknown as AccountView;
  const sidebar = render(Sidebar, {
    account,
    current,
    page,
    onnavigate: () => {},
  });
  const rows = (list: string) =>
    [
      ...sidebar.target.querySelectorAll(
        `ul[aria-labelledby='${list}-label'] .chat > a`,
      ),
    ].map((e) => words(e) + (e.hasAttribute("aria-current") ? "*" : ""));
  /** The words of each control marked current. */
  const marked = () =>
    [...sidebar.target.querySelectorAll("[aria-current]")].map(words);
  /** Opens the menu of `id`'s row. */
  const menu = (id: string) => {
    const link = sidebar.target.querySelector(`a[data-chat='${id}']`);
    link?.parentElement?.querySelector<HTMLElement>(".trigger")?.click();
    flushSync();
  };
  /** The link of `id`'s row. */
  const link = (id: string) =>
    sidebar.target.querySelector<HTMLElement>(`a[data-chat='${id}']`);
  return { ...sidebar, rows, marked, menu, link };
}

describe("bots' rows, in the sidebar", () => {
  it("show above the chats, the bots in their order", () => {
    views.bots = BOTS;
    const { rows, text } = show(
      [chat("a", { pin: 1 }), chat("b"), chat("c", {}), chat("d")],
      "c",
    );
    expect(text()).toMatch(/Bots .* Chats/);
    expect(rows("bots")).toEqual(["Chat a (pinned)", "Chat c*"]);
    expect(rows("chats")).toEqual(["Chat b", "Chat d"]);
  });

  it("show six bots, but of seven, five and then all", () => {
    views.bots = BOTS;
    const six = [..."abcdef"].map((id) => chat(id, {}));
    expect(show(six).rows("bots")).toHaveLength(6);

    document.body.replaceChildren();
    const seven = [..."abcdefg"].map((id) => chat(id, {}));
    const rows = show(seven).rows("bots");
    expect(rows).toHaveLength(6);
    expect(rows.slice(0, 5)).toEqual([..."abcde"].map((id) => `Chat ${id}`));
    expect(rows[5]).toBe("All 7 bots");
  });

  it("show nothing without bots, nor where the client shows none", () => {
    const ghosts = (e: Element) => e.querySelectorAll("svg[style*='--ghost-']");

    // With no bots, no list of them, but a chat can become one.
    views.bots = BOTS;
    const none = show([chat("a")]);
    expect(none.target.querySelector("#bots-label")).toBeNull();
    expect(none.rows("chats")).toEqual(["Chat a"]);
    expect(none.text()).toContain("New bot");
    none.menu("a");
    expect(none.text()).toContain("Make this a bot");

    // With the switch off, a bot is a chat like the rest, and nothing makes
    // one.
    document.body.replaceChildren();
    views.bots = null;
    const { target, rows, text, menu } = show([
      chat("a", { pin: 1 }),
      chat("b"),
    ]);
    expect(target.querySelector("#bots-label")).toBeNull();
    expect(rows("chats")).toEqual(["Chat a", "Chat b"]);
    expect(ghosts(target)).toHaveLength(0);
    expect(text()).not.toContain("New bot");
    menu("a");
    expect(text()).toContain("Rename");
    expect(text()).not.toContain("Make this a bot");

    // Where the client shows bots, the same bot has its ghost.
    document.body.replaceChildren();
    views.bots = BOTS;
    expect(ghosts(show([chat("a", { pin: 1 })]).target)).toHaveLength(1);
  });

  it("move a pinned bot up and down, and pin and unpin", () => {
    views.bots = BOTS;
    const { target, click, menu } = show([
      chat("a", { pin: 1 }),
      chat("b", { pin: 2 }),
      chat("c", {}),
    ]);
    menu("a");
    expect(target.textContent).not.toContain("Move up");
    click("Move down");
    menu("b");
    click("Move up");
    menu("b");
    click("Unpin");
    menu("c");
    click("Pin to top");
    const kept = { name: null, color: null, shape: null };
    expect(sent).toEqual([
      { kind: "order_bots", bots: ["b", "a"] },
      { kind: "order_bots", bots: ["b", "a"] },
      { kind: "set_bot", chat: "b", ...kept, pin: false },
      { kind: "set_bot", chat: "c", ...kept, pin: true },
    ]);
  });

  it("drag a pinned bot to another pinned bot's place", () => {
    views.bots = BOTS;
    const { target } = show([
      chat("a", { pin: 1 }),
      chat("b", { pin: 2 }),
      chat("c", { pin: 3 }),
      chat("d", {}),
    ]);
    const row = (id: string) =>
      target.querySelector(`a[data-chat='${id}']`)!.parentElement!;
    const drag = (type: string, id: string) => {
      const event = new Event(type, { bubbles: true, cancelable: true });
      row(id).dispatchEvent(event);
      flushSync();
      return event;
    };
    drag("dragstart", "a");
    // An unpinned bot's row takes no drop.
    expect(drag("dragover", "d").defaultPrevented).toBe(false);
    expect(drag("dragover", "c").defaultPrevented).toBe(true);
    drag("drop", "c");
    expect(sent).toEqual([{ kind: "order_bots", bots: ["b", "c", "a"] }]);
  });

  it("move only bots pinned in the log", () => {
    views.bots = BOTS;
    const { target, click } = show([
      chat("a", { pin: 1 }),
      chat("b", { pin: 2, pending: true }),
      chat("c", { pin: 3 }),
    ]);
    const row = target.querySelector(`a[data-chat='b']`)!.parentElement!;
    expect(row.getAttribute("draggable")).toBe("false");
    row.querySelector<HTMLElement>(".trigger")!.click();
    flushSync();
    expect(target.textContent).not.toContain("Move up");
    expect(target.textContent).not.toContain("Move down");
    click("Unpin");
    expect(sent).toEqual([
      {
        kind: "set_bot",
        chat: "b",
        name: null,
        color: null,
        shape: null,
        pin: false,
      },
    ]);
  });

  it("start no drag from a row that doesn't move", () => {
    views.bots = BOTS;
    const { target } = show([
      chat("a", { pin: 1 }),
      chat("b", { pin: 2, pending: true }),
      chat("c", {}),
    ]);
    const link = (id: string) =>
      target.querySelector<HTMLElement>(`a[data-chat='${id}']`)!;
    const drag = (type: string, e: Element) => {
      const event = new Event(type, { bubbles: true, cancelable: true });
      e.dispatchEvent(event);
      flushSync();
      return event;
    };
    // A link drags by itself, and its drag bubbles to its row.
    for (const id of ["b", "c"]) {
      drag("dragstart", link(id));
      expect(drag("dragover", link("a").parentElement!).defaultPrevented).toBe(
        false,
      );
      drag("drop", link("a").parentElement!);
    }
    expect(target.querySelector(".dragged")).toBeNull();
    expect(sent).toEqual([]);
  });

  it("take a drop only on a bot that moves", () => {
    views.bots = BOTS;
    const { target } = show([
      chat("a", { pin: 1 }),
      chat("b", { pin: 2, pending: true }),
      chat("c", { pin: 3 }),
    ]);
    const row = (id: string) =>
      target.querySelector(`a[data-chat='${id}']`)!.parentElement!;
    const drag = (type: string, id: string) => {
      const event = new Event(type, { bubbles: true, cancelable: true });
      row(id).dispatchEvent(event);
      flushSync();
      return event;
    };
    drag("dragstart", "a");
    expect(drag("dragover", "b").defaultPrevented).toBe(false);
    expect(drag("drop", "b").defaultPrevented).toBe(false);
    expect(sent).toEqual([]);
    expect(drag("dragover", "c").defaultPrevented).toBe(true);
    drag("drop", "c");
    expect(sent).toEqual([{ kind: "order_bots", bots: ["b", "c", "a"] }]);
  });
});

describe("bots' rows and focus", () => {
  it("keep focus on the bot that moved, or the row in its place", () => {
    views.bots = BOTS;
    const { click, menu, link } = show([
      chat("a", { pin: 1 }),
      chat("b", { pin: 2 }),
      chat("c", {}),
    ]);
    menu("a");
    click("Move down");
    views.chats = [chat("b", { pin: 1 }), chat("a", { pin: 2 }), chat("c", {})];
    flushSync();
    expect(document.activeElement).toBe(link("a"));

    menu("a");
    click("Unpin");
    views.chats = [chat("b", { pin: 1 }), chat("a", {}), chat("c", {})];
    flushSync();
    expect(document.activeElement).toBe(link("a"));
  });

  it("move focus to the next row when the bot leaves the rows", () => {
    views.bots = BOTS;
    const rest = [..."bcdefg"].map((id) => chat(id, {}));
    const { click, menu, link } = show([chat("a", { pin: 1 }), ...rest]);
    menu("a");
    click("Unpin");
    // Unpinned, it last did something, so it is behind "All 7 bots".
    views.chats = [...rest, chat("a", {})];
    flushSync();
    expect(link("a")).toBeNull();
    expect(document.activeElement).toBe(link("b"));
  });

  it("focus a chat made a bot on its row among the bots", async () => {
    views.bots = BOTS;
    const { menu, link, control } = show([chat("a"), chat("b", {})]);
    menu("a");
    control("Make this a bot").click();
    flushSync();
    const buttons = document.querySelectorAll<HTMLElement>("dialog button");
    [...buttons]
      .find((b) => b.textContent?.trim() === "Make it a bot")!
      .click();
    await vi.waitFor(() => expect(sent).toHaveLength(1));
    views.chats = [chat("a", { pending: true }), chat("b", {})];
    flushSync();
    expect(link("a")?.closest("ul")?.getAttribute("aria-labelledby")).toBe(
      "bots-label",
    );
    expect(document.activeElement).toBe(link("a"));
  });

  it("mark one link current on the Bots page", () => {
    views.bots = BOTS;
    const two = [chat("a", { pin: 1 }), chat("b", {})];
    expect(show(two, null, "bots").marked()).toEqual(["Bots"]);

    document.body.replaceChildren();
    const seven = [..."abcdefg"].map((id) => chat(id, {}));
    expect(show(seven, null, "bots").marked()).toEqual(["All 7 bots"]);
  });

  it("mark New bot current while the new bot waits", () => {
    views.bots = BOTS;
    newBot.bot = { name: "Plants", ghost: { color: "lime", shape: "tall" } };
    expect(show([chat("a")]).marked()).toEqual(["New bot"]);
    newBot.bot = null;
    flushSync();
    expect(show([chat("a")]).marked()).toEqual(["New chat"]);
  });
});

describe("a moved id", () => {
  it("takes the place of the id it moves to", () => {
    expect(moved(["a", "b", "c"], "a", 2)).toEqual(["b", "c", "a"]);
    expect(moved(["a", "b", "c"], "c", 0)).toEqual(["c", "a", "b"]);
    expect(moved(["a", "b", "c"], "b", 0)).toEqual(["b", "a", "c"]);
  });
});
