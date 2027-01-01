/** Why the account can spend nothing, where the user looks for it. */

import type { CreditsView, HomeKind } from "../../wasm/lexe_bot_wasm.js";
import { composerLimit } from "./simple";

/**
 * Whether the account can run:
 * - `unread`: unknown, so neither the plan nor its want shows as fact;
 * - `start` or `come_back`: not without its plan, to start, or to pay what
 *   it owes on;
 * - `out`: not, for another reason, mostly its weekly credits used
 *   up or its credit below zero;
 * - `free_out`: not on the free tier, until the day's free credits come
 *   back or their pause ends, or the plan starts, which the chat box's
 *   place says; or not on Cloud, whose computer's credits are spent;
 * - `ready`: it can.
 */
export type Standing =
  | "unread"
  | "start"
  | "come_back"
  | "out"
  | "free_out"
  | "ready";

export function standing(credits: CreditsView | null): Standing {
  // The core shows no credit until its first read.
  const at = credits?.summary?.standing;
  if (!at) return "unread";
  if (at.kind !== "out") return "ready";
  switch (at.why) {
    case "no_plan":
    case "broken":
      return "start";
    case "lapsed":
    case "ended":
    case "retrying":
      return "come_back";
    case "day_spent":
    case "door":
    case "sign_in":
    case "computer_spent":
      return "free_out";
    // On the free tier, by a debt the day's credits don't pay.
    case "below_zero":
      return credits?.free ? "free_out" : "out";
    default:
      return "out";
  }
}

/** Whether the account can't run without its plan. */
export function needsPlan(at: Standing): at is "start" | "come_back" {
  return at === "start" || at === "come_back";
}

/** What keeps Debug from replaying a chat on the free tier. */
export function freeLimitReason(
  credits: CreditsView | null,
  home: HomeKind,
  now: number,
): string | null {
  const summary = credits?.summary;
  if (summary?.standing.kind !== "out" || standing(credits) !== "free_out") {
    return null;
  }
  const { why } = summary.standing;
  if (why === "computer_spent" && home !== "cloud") return null;
  if (why === "door" && credits?.why_out_message)
    return credits.why_out_message;
  return composerLimit(summary, now);
}

/** Why the account is out of credit, in a few words, while it is. */
function outWords(credits: CreditsView) {
  const at = credits.summary?.standing;
  if (at?.kind !== "out") return null;
  switch (at.why) {
    case "no_plan":
    case "broken":
      return "No plan";
    case "lapsed":
    case "ended":
      return "Plan lapsed";
    case "retrying":
      return "Plan paused";
    case "used_up":
      return "Out of credits";
    case "below_zero":
      return "Credit below zero";
    default:
      return null;
  }
}

/** `outWords`, or plain "Out of credit" while why isn't known. */
export function outLabel(credits: CreditsView | null): string {
  return (credits && outWords(credits)) ?? "Out of credit";
}
