/** Where a chat's turn stands, as the list, the header and Stop say it. */

import type {
  ChatSummary,
  ChatView,
  CreditsView,
  HomeView,
  RunView,
} from "../../wasm/lexe_bot_wasm.js";
import { waitedFor, waitsForCredit } from "../main/homes";

/** A turn's end's notice, when the turn ended but showed nothing. */
export const NO_ANSWER = "No answer came back.";

/** How a turn ended whose last response stopped at the model's limit. */
export const CUT_OFF = "The model reached its reply limit before it finished.";

/** The note under such a turn. */
export const CUT_OFF_NOTE = `${CUT_OFF} Its thinking counts toward that limit.`;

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
  // A stop waiting for its home counts as work under way.
  if (run === "stopping") return "working";
  if (pending || run === "queued") return "pending";
  if (run === "waiting_approval") return "you";
  return run === "idle" ? null : "working";
}

/** What a message waiting to be sent shows under it. */
export interface SendWait {
  label: string;
  /** Something runs to send it, which a spinner shows. */
  busy: boolean;
}

/** A message on its way. */
export const SENDING: SendWait = { label: "Sending", busy: true };

/**
 * What a message of `chat` waiting to be sent shows under it, by what holds
 * it:
 * - its halted home: nothing, as the home's notice says why;
 * - this device `stopped` syncing: that it isn't sent;
 * - `home` waking: the wake;
 * - nothing running that would reach `home`: the home.
 */
export function sendWait(
  chat: Pick<ChatView, "run">,
  home: HomeView | undefined,
  credits: CreditsView | null,
  stopped: boolean,
): SendWait | null {
  if (chat.run === "halted") return null;
  if (stopped) return { label: "Not sent", busy: false };
  if (!home) return SENDING;
  const state = home.state;
  if (state.kind === "waking") {
    return { label: `Waiting for ${home.name} to wake`, busy: true };
  }
  const held =
    !!waitsForCredit(home, credits) ||
    state.kind === "failed" ||
    state.kind === "unreachable" ||
    state.kind === "offline" ||
    state.kind === "unpaired" ||
    (state.kind === "no_computer" && state.next === "with_plan");
  if (!held) return SENDING;
  return { label: `Waiting for ${waitedFor(home)}`, busy: false };
}

/**
 * What a message that a turn's Continue sent for the user shows, of what it
 * waits for: anything that holds it, but not that it is on its way, as the
 * user sent no message.
 */
export function continueWait(wait: SendWait | null): SendWait | null {
  return wait === SENDING ? null : wait;
}

/**
 * What a message waits for in the bot `bot`, behind a routine's run whose
 * state is `run`: the run's end, or, while the run waits at a call for the
 * person's answer, the person. Null once the run is over.
 */
export function routineRunWait(run: RunView, bot: string): SendWait | null {
  if (run === "idle" || run === "halted") return null;
  if (run === "waiting_approval") {
    return { label: "Answer the request above, or stop the run", busy: false };
  }
  return { label: `Waits for ${bot}'s run to finish`, busy: true };
}

/**
 * Whether a turn runs that Stop can stop: not one stopping already, nor one
 * that waits for the user while its home isn't online, where a stop would
 * reach no home, and Deny ends the call.
 */
export function canStop(
  chat: Pick<ChatView, "run">,
  home: HomeView | undefined,
): boolean {
  if (chat.run === "idle" || chat.run === "stopping") return false;
  return chat.run !== "waiting_approval" || home?.state.kind === "online";
}
