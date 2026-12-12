/** Where a chat's turn stands, as the list, the header and Stop say it. */

import type {
  ChatSummary,
  ChatView,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";

/** A turn's end's notice, when the turn ended but showed nothing. */
export const NO_ANSWER = "No answer came back.";

/**
 * The marker by a chat: waiting for its home to take it, waiting for the
 * user at a gated call or to start its halted home over, or working.
 */
export type ChatMarker = "pending" | "you" | "working" | null;

export function chatMarker({
  pending,
  run,
}: Pick<ChatSummary, "pending" | "run">): ChatMarker {
  // A halted home's request is pending too, but only the user moves it.
  if (run === "halted") return "you";
  if (pending || run === "queued") return "pending";
  if (run === "waiting_approval") return "you";
  return run === "idle" ? null : "working";
}

/**
 * Whether a turn runs that Stop can stop: not one that waits for the user
 * while its home isn't online, where a stop would reach no home, and Deny
 * ends the call.
 */
export function canStop(
  chat: Pick<ChatView, "run">,
  home: HomeView | undefined,
): boolean {
  if (chat.run === "idle") return false;
  return chat.run !== "waiting_approval" || home?.state.kind === "online";
}
