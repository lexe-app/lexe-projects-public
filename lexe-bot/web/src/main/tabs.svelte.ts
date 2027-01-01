/**
 * The tabs of the panel beside a chat: each chat's own, kept in memory until
 * the page reloads. A tab shows a page that the agent wrote, or the file
 * browser at a place of its own.
 */

import { MediaQuery } from "svelte/reactivity";
import { device } from "../lib/device.svelte";
import {
  type FilesPlace,
  folderPlace,
  openPane,
  parseRoute,
  router,
} from "../lib/router.svelte";
import { onAccountGone, onChatGone, views } from "../lib/views.svelte";

/** What a tab shows. */
export type TabContent =
  /** The page that the file at `path` on `home` holds. */
  | { kind: "page"; home: string; path: string }
  /** The file browser at `place`, which its moves change. */
  | { kind: "files"; place: FilesPlace };

export type Tab = { id: number; content: TabContent };

/** Whether `a` and `b` show the same page, file or folder. */
function sameContent(a: TabContent, b: TabContent): boolean {
  if (a.kind === "page") {
    return b.kind === "page" && a.home === b.home && a.path === b.path;
  }
  if (b.kind === "page") return false;
  const [p, q] = [a.place, b.place];
  if (p.home !== q.home || p.trash !== q.trash || p.file !== q.file) {
    return false;
  }
  return p.trash || p.file !== null || p.path === q.path;
}

let lastId = 0;

/**
 * One chat's tabs: their order, the one shown, and whether the panel is
 * hidden, its tabs kept.
 */
export class ChatTabs {
  tabs = $state<Tab[]>([]);
  /** The tab shown; null while there are none. */
  active = $state<number | null>(null);
  hidden = $state(false);

  /** The tab shown, if any. */
  get current(): Tab | undefined {
    return this.tabs.find((tab) => tab.id === this.active);
  }

  /** The tab that shows `content` already, if one does. */
  find(content: TabContent): Tab | undefined {
    return this.tabs.find((tab) => sameContent(tab.content, content));
  }

  /**
   * Shows `content`, and the panel: in the tab that shows it already,
   * unless `fresh`, else in a new tab at the end.
   */
  open(content: TabContent, fresh = false): void {
    const found = fresh ? undefined : this.find(content);
    const id = found?.id ?? ++lastId;
    if (!found) this.tabs.push({ id, content });
    this.active = id;
    this.hidden = false;
  }

  /** Closes tab `id`; the one after it shows in its place, else the one before. */
  close(id: number): void {
    const at = this.tabs.findIndex((tab) => tab.id === id);
    if (at < 0) return;
    this.tabs.splice(at, 1);
    if (this.active !== id) return;
    this.active = (this.tabs[at] ?? this.tabs[at - 1])?.id ?? null;
  }

  /** Moves the file browser of tab `id` to `place`. */
  move(id: number, place: FilesPlace): void {
    const tab = this.tabs.find((each) => each.id === id);
    if (tab?.content.kind === "files") tab.content = { kind: "files", place };
  }
}

/** The chat whose page shows, beside which its tabs show; null elsewhere. */
export function chatShown(): string | null {
  const route = parseRoute(router.path);
  if (route.page !== "chat" || !route.chat) return null;
  return views.chat?.id === route.chat ? route.chat : null;
}

/** Each chat's tabs, by its id. */
const chats = new Map<string, ChatTabs>();
onChatGone((chat) => chats.delete(chat));
onAccountGone(() => chats.clear());

/**
 * Chat `chat`'s tabs, none at first. Read in a `$derived`, not in markup:
 * the reaction that makes them doesn't track what it reads of them.
 */
export function tabsOf(chat: string): ChatTabs {
  let tabs = chats.get(chat);
  if (!tabs) {
    tabs = new ChatTabs();
    chats.set(chat, tabs);
  }
  return tabs;
}

/** Whether the open sidebar, the chat and the panel have room. */
const roomOpen = new MediaQuery("(min-width: 1100px) and (min-width: 68em)");
/** Likewise with the sidebar collapsed, which takes 13.75rem less. */
const roomCollapsed = new MediaQuery(
  "(min-width: 880px) and (min-width: 54.25em)",
);

/**
 * Whether the window has room for the panel beside the chat and the sidebar
 * as it is, open or collapsed, even with a large default font.
 */
export const wide = {
  get current(): boolean {
    return (device.sidebarCollapsed ? roomCollapsed : roomOpen).current;
  },
};

/** Whether the panel over the chat, in a narrow window, is in the history. */
function overlaid(): boolean {
  return router.viewer?.content.kind === "tabs";
}

/**
 * Whether `tabs`' panel shows: beside its chat in a wide window, unless
 * hidden; over it in a narrow one, while that is a step in the history.
 */
export function panelShown(tabs: ChatTabs): boolean {
  if (!tabs.tabs.length) return false;
  return wide.current ? !tabs.hidden : overlaid();
}

/** Whether `tabs`' panel shows beside its chat. */
export function panelBeside(tabs: ChatTabs): boolean {
  return wide.current && panelShown(tabs);
}

/** The least width of the chat beside the panel, in px, as `Main` has it. */
export const CHAT_MIN = 360;

/**
 * The least width of the panel beside a chat, in px, as its handle keeps it:
 * room for a file's path on one line, and a table of three columns.
 */
export const PANEL_MIN = 400;

/**
 * The width under which a drag of the panel's handle, let go, hides the
 * panel, in px: the width the pointer would give it, as the panel itself
 * stays at `PANEL_MIN`.
 */
export const PANEL_HIDES = 240;

/**
 * The panel's width beside a chat, in px, as a drag or the keyboard last set
 * it: one for every chat, until the page reloads. Null for its share of the
 * room until then.
 */
export const panelWidth = $state<{ current: number | null }>({
  current: null,
});

/**
 * Shows `tabs`' panel as it was. In a narrow window it covers the chat as a
 * step in the history, which Back takes away.
 */
export function showPanel(tabs: ChatTabs): void {
  tabs.hidden = false;
  const session = views.session;
  if (wide.current || overlaid() || session?.kind !== "ready") return;
  openPane({ kind: "tabs" }, session.account.number);
}

/**
 * Hides `tabs`' panel, and keeps its tabs: over the chat, by a step back in
 * the history.
 */
export function hidePanel(tabs: ChatTabs): void {
  if (overlaid()) history.back();
  else tabs.hidden = true;
}

/**
 * Hides chat `chat`'s panel if it shows, else shows it as it was; with no
 * tabs, opens one on the file browser at `home`'s top folder.
 */
export function toggleTabs(chat: string, home: string | undefined): void {
  const tabs = tabsOf(chat);
  if (panelShown(tabs)) hidePanel(tabs);
  else if (tabs.tabs.length) showPanel(tabs);
  else if (home) openTab(chat, { kind: "files", place: folderPlace(home) });
}

/**
 * Gives the focus to the tabs button at `place`: the chat's header, or the
 * panel's strip. Called as the panel shows or hides beside the chat, so that
 * the focus stays on the screen's same spot.
 */
export function focusTabsButton(place: "chat" | "panel"): void {
  document
    .querySelector<HTMLElement>(`.tabs-toggle[data-place="${place}"]`)
    ?.focus();
}

/** What asks before the tab shown goes, while an edit in it may be lost. */
let ask: (() => Promise<boolean>) | null = null;

/** Has `question` asked before the tab shown goes, until unset. */
export function guardTab(question: (() => Promise<boolean>) | null): void {
  ask = question;
}

/** Whether the tab shown may go: asked, while it holds an edit. */
export async function tabMayGo(): Promise<boolean> {
  return !ask || (await ask());
}

/**
 * Shows `content` in chat `chat`'s panel: in the tab that shows it already,
 * unless `fresh`, else in a new tab; once an edit in the tab shown may go.
 * With no edit to ask about, it shows at once.
 */
export async function openTab(
  chat: string,
  content: TabContent,
  fresh = false,
): Promise<void> {
  const tabs = tabsOf(chat);
  const found = fresh ? undefined : tabs.find(content);
  if (found?.id !== tabs.active && ask && !(await ask())) return;
  tabs.open(content, fresh);
  showPanel(tabs);
}
