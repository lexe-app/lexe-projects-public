// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type {
  AccountView,
  ChatSummary,
  ChatView,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { NO_BLOCKS } from "../lib/blocks";
import { views } from "../lib/views.svelte";
import Sidebar from "../main/Sidebar.svelte";
import { creditsView } from "../test/credits";
import { sizeMessageList } from "../test/list";
import { render } from "../test/mount.svelte";
import ChatPage from "./ChatPage.svelte";

const online: HomeView = {
  id: "h",
  name: "Cloud",
  kind: "cloud",
  state: { kind: "online", computer: "ready" },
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

/** A new chat its home took, which the log doesn't have yet. */
const taken: ChatView = {
  id: "c",
  home: "h",
  title: "Notes",
  model: null,
  run: "thinking",
  model_quiet: false,
  cost: null,
  waiting_since: null,
  pending: false,
  held: false,
  browser: false,
  bot: null,
  level: null,
};

const summary = (chat: ChatView): ChatSummary => {
  const { id, home, title, run, pending, held, bot, level } = chat;
  return {
    id,
    home,
    title,
    updated_at: 0,
    run,
    pending,
    held,
    unread: false,
    bot,
    level,
  };
};

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

sizeMessageList();

afterEach(() => {
  views.session = null;
  views.homes = [];
  views.chats = [];
  views.chat = null;
  views.blocks = NO_BLOCKS;
});

/**
 * The sidebar and the page of `chat`, and its menus, for a client that sends
 * feedback if `sendsFeedback`.
 */
function show(chat: ChatView, sendsFeedback = true) {
  views.homes = [online];
  views.credits = creditsView(null);
  const account = {
    number: "1234 567 894",
    email: null,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
    sends_feedback: sendsFeedback,
  } as unknown as AccountView;
  views.session = { kind: "ready", account };
  render(Sidebar, {
    account,
    current: chat.id,
    page: "chat",
    onnavigate: () => {},
  });
  render(ChatPage, {});
  const setChat = (chat: ChatView) => {
    views.chats = [summary(chat)];
    views.chat = chat;
    views.blocks = { chat: chat.id, items: [] };
    flushSync();
  };
  setChat(chat);

  /** The items of the menu that `label`'s button opens, which it closes. */
  const items = (label: string) => {
    const trigger = document.querySelector<HTMLElement>(
      `button[aria-label="${label}"]`,
    );
    if (!trigger) throw new Error(`No ${label}`);
    trigger.click();
    flushSync();
    const menu = document.querySelector(`[role=menu][aria-label="${label}"]`);
    const found = [...(menu?.querySelectorAll("[role=menuitem]") ?? [])];
    trigger.click();
    flushSync();
    return found.map(words);
  };
  return { setChat, items };
}

describe("a chat's menus", () => {
  it("offer Export once the device holds the chat", () => {
    const { setChat, items } = show(taken);
    expect(items("Chat actions")).toEqual([
      "New chat on this home",
      "Share feedback",
      "Delete",
    ]);
    expect(items("More for Notes")).toEqual([
      "Rename",
      "Share feedback",
      "Delete",
    ]);

    setChat({ ...taken, held: true });
    expect(items("Chat actions")).toEqual([
      "New chat on this home",
      "Export",
      "Share feedback",
      "Delete",
    ]);
    expect(items("More for Notes")).toEqual([
      "Rename",
      "Export",
      "Share feedback",
      "Delete",
    ]);
  });

  it("offer no feedback where the client can't send it", () => {
    const { items } = show({ ...taken, held: true }, false);
    expect(items("Chat actions")).toEqual([
      "New chat on this home",
      "Export",
      "Delete",
    ]);
    expect(items("More for Notes")).toEqual(["Rename", "Export", "Delete"]);
    expect(document.body.textContent).not.toContain("Share feedback");
  });
});
