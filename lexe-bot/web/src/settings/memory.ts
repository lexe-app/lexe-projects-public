/** What a home's agent remembers, as Settings shows it. */

import type {
  ChangeView,
  HomeView,
  MemoryEntryView,
} from "../../wasm/lexe_bot_wasm.js";
import { dayWithYear, LOCAL_TZ, when } from "../lib/format";
import type { ConfirmOptions } from "../ui/confirm";

/** The id of `home`'s memory block in Settings, for a chat's link to it. */
export function memoryBlock(home: string): string {
  return `memory-${home}`;
}

/**
 * How much of a limit of `max` a length `len` takes, from 80% of it on:
 * `7,412 of 8,000`, or past it `8,123 of 8,000, 123 over`; else null.
 */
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

/**
 * The days of `note` in the IANA time zone `zone`: `Added 2 Mar 2026 · Last
 * came up 14 Mar 2026`, or one of them, where it has no other or both are the
 * same day; null where it has neither.
 */
export function daysLine(
  { recorded, last_came_up }: MemoryEntryView,
  zone = LOCAL_TZ,
): string | null {
  const added = recorded === null ? null : dayWithYear(recorded, zone);
  const cameUp = last_came_up === null ? null : dayWithYear(last_came_up, zone);
  const parts = [
    added && `Added ${added}`,
    cameUp && cameUp !== added && `Last came up ${cameUp}`,
  ];
  return parts.filter(Boolean).join(" · ") || null;
}

/** What the block says under its heading, in `home`'s words for itself. */
export function memoryIntro(home: HomeView): string {
  return (
    "Your agent keeps these memories from one chat to the next. Every " +
    `new chat on ${home.name} starts with them.`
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

/**
 * The question before a note of `home`'s memory is deleted. Only while
 * lexe.bot `erases` notes, as `erasesEntries` says, does it say the note is
 * erased, and can't be undone.
 */
export function deleteDialog(home: HomeView, erases: boolean): ConfirmOptions {
  const body = `New chats on ${home.name} start without it.`;
  return {
    title: "Delete this memory?",
    body: erases
      ? `${body} The memory is erased from your devices and our servers. ` +
        "Deleting can't be undone. Chats you already have keep what they " +
        "started with."
      : body,
    confirmLabel: "Delete",
  };
}

/** The question before a note's new text replaces the user's edits. */
export const DROP_EDITS: ConfirmOptions = {
  title: "Drop your edits?",
  body: "The card shows what your agent keeps now.",
  confirmLabel: "Drop edits",
};
