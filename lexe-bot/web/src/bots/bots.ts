/** A client's bots, their routines, and the words for their ghosts. */

import type {
  BotView,
  ChatSummary,
  GhostColor,
  GhostShape,
  RoutineView,
} from "../../wasm/lexe_bot_wasm.js";
import { when } from "../lib/format";

/** A chat that is a bot. */
export type BotSummary = ChatSummary & { bot: BotView };

/**
 * The bots among `chats`, in the chats' order: the pinned ones first, in the
 * person's order, then the rest, the one that last did something first.
 */
export function botsOf(chats: readonly ChatSummary[]): BotSummary[] {
  return chats.filter((chat): chat is BotSummary => chat.bot !== null);
}

/** `bot`'s routines. */
export function routinesOf(
  routines: readonly RoutineView[],
  bot: string,
): RoutineView[] {
  return routines.filter((routine) => routine.chat === bot);
}

/**
 * The routines that post in no bot of `chats`: those of a home that hasn't
 * moved its routines into bots.
 */
export function looseRoutines(
  routines: readonly RoutineView[],
  chats: readonly ChatSummary[],
): RoutineView[] {
  const bots = new Set(botsOf(chats).map((chat) => chat.id));
  return routines.filter((routine) => !routine.chat || !bots.has(routine.chat));
}

/** What a routine did last, in a few words, as the Bots page lists it. */
export function lastRun(routine: RoutineView, now = Date.now()): string {
  const ran =
    routine.last_run === null
      ? "hasn't run yet"
      : `last ran ${when(routine.last_run, now)}`;
  return routine.enabled || routine.done ? ran : `off, ${ran}`;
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
