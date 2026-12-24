/**
 * What the app's live region says to a screen reader: a reply once it is
 * written, an approval or a question the agent asks, how a turn ended
 * early, and a new code on its way. The list itself stays quiet, so that
 * a streamed reply isn't read a token at a time.
 */

import type { Block } from "../../wasm/lexe_bot_wasm.js";
import { markdownText } from "../chat/markdown";
import { CUT_OFF, NO_ANSWER } from "../chat/run";
import { titleText } from "../chat/tool";
import type { BlockList, BlocksUpdate } from "./blocks";
import { sentence } from "./format";

export const live = $state({ message: "" });

/** The most of a reply read out; the rest is in the list. */
const MAX_REPLY = 600;

/** The messages still to be said, after the pause that `announce` takes. */
const pending = new Map<string, ReturnType<typeof setTimeout>>();

export function announce(message: string): void {
  // Cleared first, so that the same message twice is read twice.
  live.message = "";
  clearTimeout(pending.get(message));
  const said = setTimeout(() => {
    pending.delete(message);
    live.message = message;
  }, 50);
  pending.set(message, said);
}

/**
 * Takes back `message`, said or still to be, once it no longer holds, so
 * that the live region doesn't keep it and the next time it's said is read.
 */
export function withdraw(message: string): void {
  clearTimeout(pending.get(message));
  pending.delete(message);
  if (live.message === message) live.message = "";
}

/**
 * Takes back all that was said or is still to be, which may quote a deleted
 * chat.
 */
export function withdrawAll(): void {
  for (const said of pending.values()) clearTimeout(said);
  pending.clear();
  live.message = "";
}

/** Announces what `update` changed in `before`, the open chat's blocks. */
export function announceChanges(before: BlockList, update: BlocksUpdate): void {
  // A chat that opens shows its history, which isn't news.
  if (before.chat !== update.chat || before.items.length === 0) return;
  for (const block of update.blocks) {
    const prior = before.items.findLast((b) => b.key === block.key);
    const message = announcement(prior, block);
    if (message) announce(message);
  }
}

function announcement(prior: Block | undefined, block: Block): string | null {
  const content = block.content;
  switch (content.kind) {
    case "assistant": {
      const was = prior?.content;
      if (was?.kind !== "assistant" || !was.streaming || content.streaming) {
        return null;
      }
      const text = markdownText(content.markdown);
      return text.length > MAX_REPLY ? `${text.slice(0, MAX_REPLY)}…` : text;
    }
    case "approval": {
      const was = prior?.content;
      const asked = content.state.kind === "asked";
      if (!asked || (was?.kind === "approval" && was.state.kind === "asked")) {
        return null;
      }
      const why = content.why ? ` ${sentence(content.why)}` : "";
      const asks = `The agent asks first: ${titleText(content.title)}.`;
      const choices = content.always
        ? "Allow, Always allow or Deny"
        : "Allow or Deny";
      return `${asks}${why} Choose ${choices}.`;
    }
    case "question": {
      const was = prior?.content;
      if (content.state.kind !== "waiting" || was?.kind === "question") {
        return null;
      }
      const options = sentence(content.options.join(", "));
      return `The agent asks: ${sentence(content.question)} ${options}`;
    }
    case "hand_over": {
      const was = prior?.content;
      if (content.state.kind !== "waiting" || was?.kind === "hand_over") {
        return null;
      }
      const task = sentence(content.task);
      return (
        `The agent hands you its browser: ${task} ` +
        "Open the browser, then answer."
      );
    }
    case "turn_end": {
      if (prior) return null;
      const { outcome } = content;
      if (outcome.kind === "stopped") return "Stopped.";
      if (outcome.kind === "steps") {
        return `Stopped after ${outcome.steps} steps.`;
      }
      if (outcome.kind === "no_credit") {
        return `The agent stopped. ${outcome.message}`;
      }
      if (outcome.kind === "no_answer") return NO_ANSWER;
      if (outcome.kind === "cut") return CUT_OFF;
      return `The agent couldn't finish. ${outcome.message}`;
    }
    default:
      return null;
  }
}
