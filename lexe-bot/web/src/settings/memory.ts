/** What a home's agent remembers, as Settings shows it. */

import type { ChangeView, HomeView } from "../../wasm/lexe_bot_wasm.js";
import { when } from "../lib/format";
import type { ConfirmOptions } from "../ui/confirm";

/** The id of `home`'s memory block in Settings, for a chat's link to it. */
export function memoryBlock(home: string): string {
  return `memory-${home}`;
}

/** `text`'s length as the core measures a memory: its bytes in UTF-8. */
export function memoryLen(text: string): number {
  return new TextEncoder().encode(text).length;
}

/**
 * How much of a memory of at most `max` bytes `text` takes, from 80% of it
 * on: `7,412 of 8,000`, or past it `8,123 of 8,000, 123 over`; else null.
 */
export function memoryCount(
  text: string,
  max: number,
): { line: string; over: boolean } | null {
  return count(memoryLen(text), max);
}

/** A length `len` of at most `max`, as {@link memoryCount} says it. */
export function count(
  len: number,
  max: number,
): { line: string; over: boolean } | null {
  if (len < max * 0.8) return null;
  const line = `${len.toLocaleString("en")} of ${max.toLocaleString("en")}`;
  const over = len - max;
  return over > 0
    ? { line: `${line}, ${over.toLocaleString("en")} over`, over: true }
    : { line, over: false };
}

/** Who changed a memory last, and when: `Changed by your agent at 9:14 AM`. */
export function changedLine(
  changed: ChangeView | null,
  now = Date.now(),
): string | null {
  if (!changed) return null;
  const by = changed.by === "agent" ? "your agent" : "you";
  return `Changed by ${by} at ${when(changed.at, now)}`;
}

/** What the block says under its heading, in `home`'s words for itself. */
export function memoryIntro(home: HomeView): string {
  return (
    "Your agent keeps this text from one chat to the next. Every new chat " +
    `on ${home.name} starts with this text.`
  );
}

/**
 * The question before clearing `home`'s memory. Only while lexe.bot `erases`
 * a memory's notes too, as `erasesEntries` says, does it say the earlier
 * versions are erased, and can't be undone.
 */
export function clearDialog(home: HomeView, erases: boolean): ConfirmOptions {
  const body = `New chats on ${home.name} start without the memory.`;
  return {
    title: `Clear what your agent remembers on ${home.name}?`,
    body: erases
      ? `${body} The memory's earlier versions are erased from your ` +
        "devices and our servers. Clearing can't be undone. Chats you " +
        "already have keep what they started with."
      : body,
    confirmLabel: "Clear",
  };
}

/** The question before the agent's new text replaces the user's edits. */
export const DROP_EDITS: ConfirmOptions = {
  title: "Drop your edits?",
  body: "The field shows what your agent keeps now.",
  confirmLabel: "Drop edits",
};
