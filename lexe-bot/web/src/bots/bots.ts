/** A client's bots, their routines, and the words for their ghosts. */

import type {
  BotView,
  ChatSummary,
  GhostColor,
  GhostShape,
  RoutineView,
} from "../../wasm/lexe_bot_wasm.js";
import { when } from "../lib/format";
import { stateLine } from "../routines/state";

/** A chat that is a bot. */
export type BotSummary = ChatSummary & { bot: BotView };

/**
 * The bots among `chats`, in the chats' order: the pinned ones first, in the
 * person's order, then the rest, the one that last did something first.
 */
export function botsOf(chats: readonly ChatSummary[]): BotSummary[] {
  return chats.filter((chat): chat is BotSummary => chat.bot !== null);
}

/** The most bots in the sidebar's rows; past it, one gives way to "All". */
const BOT_ROWS = 6;

/**
 * The bots in the sidebar's rows: all of them, up to six; past that, the
 * first five, as the last row lists them all.
 */
export function botRows(bots: readonly BotSummary[]): BotSummary[] {
  return bots.length > BOT_ROWS ? bots.slice(0, BOT_ROWS - 1) : [...bots];
}

/** The pinned bots' ids, in the person's order. */
export function pinnedIds(bots: readonly BotSummary[]): string[] {
  return bots.filter((chat) => chat.bot.pin !== null).map((chat) => chat.id);
}

/**
 * `ids` with `id` moved to `place`, the place of the id it takes, whose own
 * moves one toward where `id` was.
 */
export function moved(ids: readonly string[], id: string, place: number) {
  const rest = ids.filter((other) => other !== id);
  rest.splice(place, 0, id);
  return rest;
}

/** The chat `routine` posts in, if it has one. */
function chatOf({ posts }: RoutineView): string | null {
  return posts.kind === "chat" ? posts.id : null;
}

/** `bot`'s routines. */
export function routinesOf(
  routines: readonly RoutineView[],
  bot: string,
): RoutineView[] {
  return routines.filter((routine) => chatOf(routine) === bot);
}

/** The routines that post in no bot of `chats`. */
export function looseRoutines(
  routines: readonly RoutineView[],
  chats: readonly ChatSummary[],
): RoutineView[] {
  const bots = new Set(botsOf(chats).map((chat) => chat.id));
  return routines.filter((routine) => {
    const chat = chatOf(routine);
    return !chat || !bots.has(chat);
  });
}

/** What making a bot of `count` routines a chat again keeps and deletes. */
export function chatAgainLine(count: number): string {
  if (!count) return "Keeps the conversation.";
  const routines = count === 1 ? "its routine" : `its ${count} routines`;
  return `Keeps the conversation and deletes ${routines}.`;
}

/** That a bot's `count` routines are deleted with it, if it has any. */
export function routinesDeleted(count: number): string | null {
  if (!count) return null;
  return count === 1
    ? "Its routine is deleted too."
    : `Its ${count} routines are deleted too.`;
}

/**
 * What the Bots page says of `routine`: a run that waits for the person, in
 * the chat `waitsIn`, or was missed, in the Routines page's words, and
 * otherwise when it last ran.
 */
export function routineLine(
  routine: RoutineView,
  now = Date.now(),
): { line: string; waitsIn: string | null } {
  // Neither of these lines names the routine's home.
  const { waiting, missed } = routine;
  if (waiting) {
    const line = stateLine({ kind: "waiting", ...waiting }, "", now);
    return { line, waitsIn: waiting.chat };
  }
  if (missed) {
    const line = stateLine({ kind: "missed", missed }, "", now);
    return { line, waitsIn: null };
  }
  return { line: lastRun(routine, now), waitsIn: null };
}

/** What a routine did last, in a few words. */
export function lastRun(routine: RoutineView, now = Date.now()): string {
  const ran =
    routine.last_run === null
      ? "hasn't run yet"
      : `last ran ${when(routine.last_run, now)}`;
  if (!routine.enabled && !routine.done) return `Off, ${ran}`;
  return ran.charAt(0).toUpperCase() + ran.slice(1);
}

/** Each color's name, as a picker says it. */
export const COLOR_NAMES: Record<GhostColor, string> = {
  lime: "Lime",
  aqua: "Aqua",
  sky: "Sky",
  blue: "Blue",
  ink: "Ink",
  orchid: "Orchid",
  plum: "Plum",
  pink: "Pink",
};

/** Each shape's name, as a picker says it. */
export const SHAPE_NAMES: Record<GhostShape, string> = {
  round: "Round",
  tall: "Tall",
  wide: "Wide",
  square: "Square",
  waves: "Waves",
  points: "Points",
};
