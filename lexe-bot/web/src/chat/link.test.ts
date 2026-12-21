// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  ChatSummary,
  ChatView,
  Client,
  SyncState,
  Update,
} from "../../wasm/lexe_bot_wasm.js";
import { creditsView } from "../test/credits";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
});

const CHAT = "ab".repeat(16);
const SUMMARY: ChatSummary = {
  id: CHAT,
  home: "cd".repeat(16),
  title: "Packing",
  updated_at: 0,
  run: "idle",
  pending: false,
  held: true,
  unread: false,
  bot: null,
  level: null,
};
/** A chat the core has open from before. */
const GROCERIES: ChatView = {
  id: "ef".repeat(16),
  home: SUMMARY.home,
  title: "Groceries",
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

/**
 * The core's update of a ready session whose sync is at `state`, in a first
 * sync if `firstSync`.
 */
const ready = (state: SyncState, firstSync = false): Update => ({
  kind: "session",
  session: {
    kind: "ready",
    account: {
      number: "1234 567 894",
      email: null,
      email_refused: false,
      changing_password: false,
      deletion: null,
      sync: { state, first_sync: firstSync },
      file_cache: "mb100",
      model_consent: true,
    } as AccountView,
  },
});

/**
 * The app at `path`, chat `CHAT`'s address unless given, on a client whose
 * updates the test gives with `update`, starting as the core does: no chat
 * open, then `session`.
 */
async function start(session: Update, path = `/chat/${CHAT}`) {
  vi.resetModules();
  history.replaceState(null, "", path);
  // The app's modules afresh, Svelte with them.
  const { flushSync, mount, unmount } = await import("svelte");
  const app = await import("../lib/views.svelte");
  const router = await import("../lib/router.svelte");
  const sent: { kind: string; chat?: string | null }[] = [];
  let apply = (_: Update) => {};
  app.connect({
    subscribe: (to: (update: Update) => void) => {
      apply = to;
    },
    dispatch: (intent: { kind: string }) => sent.push(intent),
  } as unknown as Client);
  const update = (update: Update) => {
    apply(update);
    flushSync();
  };
  update({ kind: "chat", chat: null });
  update(session);

  const App = (await import("../App.svelte")).default;
  const target = document.body.appendChild(document.createElement("div"));
  const mounted = mount(App, { target });
  unmountApp = () => unmount(mounted);
  flushSync();
  const opened = () => sent.filter((intent) => intent.kind === "open_chat");
  const sends = () => sent.filter((intent) => intent.kind === "send");
  /** Follows a link to `path`, as the sidebar's do. */
  const go = (path: string) => {
    router.navigate(path);
    flushSync();
  };
  /** Types `text` in the composer and sends it with Enter. */
  const send = (text: string) => {
    const box = target.querySelector("textarea")!;
    box.value = text;
    box.dispatchEvent(new Event("input", { bubbles: true }));
    const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true });
    box.dispatchEvent(enter);
    flushSync();
  };
  return { target, update, opened, sends, go, send };
}

/** What a chat's page says while it waits for its chat, if it does. */
const waiting = (target: Element) =>
  target.querySelector(".chat-page .welcome[aria-busy]")?.textContent?.trim();

describe("a chat's address, before this device has read the chat", () => {
  it("says chats are loading while the log catches up, then opens it", async () => {
    const { target, update, opened } = await start(
      ready({ kind: "connecting" }),
    );
    expect(opened()).toEqual([]);
    expect(location.pathname).toBe(`/chat/${CHAT}`);
    // Nothing that would start a new chat in its place.
    expect(target.querySelector(".chat-page h1")?.textContent).toBe("Chat");
    expect(waiting(target)).toBe("Loading chats…");
    expect(target.querySelector("textarea")).toBeNull();

    update({ kind: "chats", chats: [SUMMARY] });
    expect(opened()).toEqual([{ kind: "open_chat", chat: CHAT }]);
  });

  it("asks for it once caught up, and goes to a new chat if it's gone", async () => {
    const { update, opened } = await start(ready({ kind: "connecting" }));
    expect(opened()).toEqual([]);
    update(ready({ kind: "live" }));
    expect(opened()).toEqual([{ kind: "open_chat", chat: CHAT }]);

    const error = {
      kind: "other",
      message: "That chat doesn't exist",
    } as const;
    update({ kind: "error", error });
    expect(location.pathname).toBe("/");
  });
});

describe("a chat's address, in a first sync", () => {
  const offline: SyncState = {
    kind: "offline",
    error: { kind: "other", message: "Can't reach lexe.bot" },
  };

  it("opens nothing while the sync is offline, then the chat once it ends", async () => {
    // The log read so far has the chat, but the list hides it.
    const { target, update, opened } = await start(ready(offline, true));
    expect(opened()).toEqual([]);
    expect(location.pathname).toBe(`/chat/${CHAT}`);
    expect(target.querySelector(".chat-page h1")?.textContent).toBe("Chat");
    const welcome = target.querySelector(".welcome[aria-busy]");
    expect(welcome?.textContent?.trim()).toBe("Can't reach lexe.bot");
    expect(target.querySelector("textarea")).toBeNull();

    update(ready({ kind: "live" }));
    expect(opened()).toEqual([{ kind: "open_chat", chat: CHAT }]);
  });

  it("says chats are loading until it ends, then opens the chat", async () => {
    const { target, update, opened } = await start(
      ready({ kind: "connecting" }, true),
    );
    expect(opened()).toEqual([]);
    expect(waiting(target)).toBe("Loading chats…");
    update(ready({ kind: "live" }));
    expect(opened()).toEqual([{ kind: "open_chat", chat: CHAT }]);
    // Asked for, it is quiet until it opens.
    expect(waiting(target)).toBe("Loading");
    update({
      kind: "chat",
      chat: { ...GROCERIES, id: CHAT, title: "Packing" },
    });
    expect(target.querySelector(".chat-page h1")?.textContent).toBe("Packing");
    expect(waiting(target)).toBeUndefined();
  });

  it("says chats are loading until it ends, then no such chat", async () => {
    const { target, update } = await start(ready({ kind: "connecting" }, true));
    expect(waiting(target)).toBe("Loading chats…");
    update(ready({ kind: "live" }));
    const error = {
      kind: "other",
      message: "That chat doesn't exist",
    } as const;
    update({ kind: "error", error });
    expect(location.pathname).toBe("/");
    expect(target.querySelector(".chat-page h1")?.textContent).toBe("New chat");
    expect(target.querySelector(".chat-page")?.textContent).not.toContain(
      "Loading chats…",
    );
  });

  it("says there is no such chat once it ends, if the log deleted it", async () => {
    const { update, opened } = await start(ready(offline, true));
    expect(opened()).toEqual([]);
    update(ready({ kind: "live" }));
    expect(opened()).toEqual([{ kind: "open_chat", chat: CHAT }]);

    const error = {
      kind: "other",
      message: "That chat doesn't exist",
    } as const;
    update({ kind: "error", error });
    expect(document.body.textContent).toContain("That chat doesn't exist");
    expect(location.pathname).toBe("/");
  });
});

describe("a chat picked on another page", () => {
  it("shows nothing of the chat open before, until it opens", async () => {
    const { target, update, opened, go } = await start(
      ready({ kind: "live" }),
      "/routines",
    );
    // The core keeps the chat open last while another page shows.
    update({ kind: "chat", chat: GROCERIES });

    go(`/chat/${CHAT}`);
    expect(opened()).toEqual([{ kind: "open_chat", chat: CHAT }]);
    expect(target.querySelector(".chat-page h1")?.textContent).toBe("Chat");
    expect(target.querySelector(".scroller")).toBeNull();

    update({
      kind: "chat",
      chat: { ...GROCERIES, id: CHAT, title: "Packing" },
    });
    expect(target.querySelector(".chat-page h1")?.textContent).toBe("Packing");
    expect(target.querySelector(".scroller")).not.toBeNull();
  });
});

describe("a new chat started on another page", () => {
  it("shows nothing of the chat open before, and sends to a new one", async () => {
    const { target, update, opened, sends, go, send } = await start(
      ready({ kind: "live" }),
      "/routines",
    );
    update({ kind: "credits", credits: creditsView(null) });
    update({ kind: "chat", chat: GROCERIES });

    go("/");
    expect(opened()).toEqual([{ kind: "open_chat", chat: null }]);
    expect(target.querySelector(".chat-page h1")?.textContent).toBe("New chat");
    expect(target.querySelector(".scroller")).toBeNull();

    // Sent before the core answers.
    send("Hello");
    expect(sends().map((intent) => intent.chat)).toEqual([null]);
  });
});
