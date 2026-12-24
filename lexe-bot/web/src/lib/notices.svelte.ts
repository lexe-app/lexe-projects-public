/**
 * Tells someone away from the page that a chat's turn ended or began to
 * wait for their OK. The tab's title counts such chats until the page is
 * seen again, and once Settings turns it on, the system shows a
 * notification for each until then. There is no service worker, so this
 * works only while a tab is open.
 */

import { SvelteSet } from "svelte/reactivity";
import type {
  ChatSummary,
  RunView,
  TurnOutcome,
} from "../../wasm/lexe_bot_wasm.js";
import { CUT_OFF, NO_ANSWER } from "../chat/run";
import type { BlockList } from "./blocks";
import { device } from "./device.svelte";
import { chatPath, navigate } from "./router.svelte";

/**
 * What a notification says of a chat whose run went from `before` to
 * `after`: that it asks for an OK, or how its turn ended, or null for
 * nothing. `outcome` is the turn's early end, null if it had none, or
 * undefined if this device can't tell, as for a chat that isn't open. A turn
 * the user stopped says nothing.
 */
export function noticeBody(
  before: RunView | undefined,
  after: RunView,
  outcome: TurnOutcome | null | undefined,
): string | null {
  // A chat seen for the first time, or whose run didn't change, says nothing.
  if (before === undefined || before === after) return null;
  if (after === "waiting_approval") return "Needs your OK";
  if (after !== "idle") return null;
  if (outcome === undefined) return "Ended";
  if (outcome === null) return "Finished";
  switch (outcome.kind) {
    case "stopped":
      return null;
    case "steps":
      return `Stopped after ${outcome.steps} steps.`;
    case "no_answer":
      return NO_ANSWER;
    case "cut":
      return CUT_OFF;
    default:
      return outcome.message;
  }
}

/** The chats' turns that ended or asked while the page went unseen. */
export class TurnNotices {
  /** The chats that ended a turn or began to ask since the page was seen. */
  readonly unseen = new SvelteSet<string>();
  #chats: readonly ChatSummary[] = [];
  #runs = new Map<string, RunView>();
  /**
   * The key of the open chat's last block as its turn began. A turn-end
   * block with this key ended an earlier turn.
   */
  #began = new Map<string, string | null>();
  /**
   * The chats told "Finished". The log can show a turn's early end after the
   * chat's run went idle, so such a chat may be told again.
   */
  #finished = new Map<string, { title: string; began: string | null }>();
  #shown = new Map<string, Notification>();
  #onseen = () => {
    if (seen()) this.#seen();
  };

  constructor() {
    document.addEventListener("visibilitychange", this.#onseen);
    window.addEventListener("focus", this.#onseen);
  }

  close(): void {
    document.removeEventListener("visibilitychange", this.#onseen);
    window.removeEventListener("focus", this.#onseen);
  }

  /**
   * Follows `chats`' runs, and `open`, the open chat's blocks, which show
   * how its turn ended. Until the account's log is `live`, a run that
   * changes is the device catching up, so it tells nothing.
   */
  follow(chats: readonly ChatSummary[], open: BlockList, live: boolean): void {
    const away = live && !seen();
    if (chats !== this.#chats) {
      const runs = this.#runs;
      this.#chats = chats;
      this.#runs = new Map(chats.map((chat) => [chat.id, chat.run]));
      for (const chat of chats) {
        this.#follow(chat, runs.get(chat.id), open, away);
      }
    }
    this.#followLateEnds(open);
  }

  #follow(
    chat: ChatSummary,
    before: RunView | undefined,
    open: BlockList,
    away: boolean,
  ): void {
    const { id, run, title } = chat;
    if (run !== "idle" && (before ?? "idle") === "idle") {
      this.#finished.delete(id);
      if (id === open.chat) this.#began.set(id, open.items.at(-1)?.key ?? null);
    }
    const ends = run === "idle";
    const outcome = ends ? this.#outcome(id, open) : null;
    const body = away ? noticeBody(before, run, outcome) : null;
    if (body !== null) this.#tell(id, title, body);
    if (body !== null && ends && outcome === null) {
      this.#finished.set(id, { title, began: this.#began.get(id) ?? null });
    }
    if (ends) this.#began.delete(id);
  }

  /**
   * How `chat`'s turn ended early, by the open chat's last block if it came
   * after `began`. Null if the turn didn't end early; undefined if `chat`
   * isn't open, so this device can't tell.
   */
  #outcome(
    chat: string,
    open: BlockList,
    began = this.#began.get(chat),
  ): TurnOutcome | null | undefined {
    if (open.chat !== chat) return undefined;
    const last = open.items.at(-1);
    if (last?.content.kind !== "turn_end" || last.key === began) return null;
    return last.content.outcome;
  }

  /** Tells again of a chat told "Finished" that now shows an early end. */
  #followLateEnds(open: BlockList): void {
    for (const [chat, { title, began }] of this.#finished) {
      const outcome = this.#outcome(chat, open, began);
      if (!outcome) continue;
      this.#finished.delete(chat);
      const body = noticeBody("thinking", "idle", outcome);
      if (body !== null) this.#tell(chat, title, body);
      else this.#withdraw(chat);
    }
  }

  #tell(chat: string, title: string, body: string): void {
    this.unseen.add(chat);
    if (!notifies()) return;
    // A later notification with this tag replaces this one.
    const notification = new Notification(title, { body, tag: chat });
    notification.onclick = () => {
      window.focus();
      navigate(chatPath(chat));
      notification.close();
    };
    this.#shown.set(chat, notification);
  }

  /**
   * Forgets `chat`, as it was deleted: closes its notification, if this page
   * made it, and counts it no more. With no service worker, one that the page
   * made before a reload can't be reached.
   */
  forget(chat: string): void {
    this.#withdraw(chat);
    this.#began.delete(chat);
    this.#finished.delete(chat);
  }

  /**
   * Forgets every chat, as the account's session on this device ended:
   * closes the notifications this page made, and counts none.
   */
  forgetAll(): void {
    this.#withdrawAll();
    this.#began.clear();
  }

  #withdraw(chat: string): void {
    this.unseen.delete(chat);
    this.#shown.get(chat)?.close();
    this.#shown.delete(chat);
  }

  #seen(): void {
    // Someone looking at the page needs no notification of it.
    this.#withdrawAll();
  }

  #withdrawAll(): void {
    for (const notification of this.#shown.values()) notification.close();
    this.unseen.clear();
    this.#finished.clear();
    this.#shown.clear();
  }
}

/** Whether the page shows, in the window that has focus. */
function seen(): boolean {
  return document.visibilityState === "visible" && document.hasFocus();
}

/** Whether the browser has notifications at all. */
export function canNotify(): boolean {
  return typeof Notification !== "undefined";
}

/** Whether the user turned notifications on, and the browser allows them. */
function notifies(): boolean {
  return device.notify && canNotify() && Notification.permission === "granted";
}
