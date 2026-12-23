/** Why the account can spend nothing, where the user looks for it. */

import type { CreditsView, HomeKind } from "../../wasm/lexe_bot_wasm.js";
import { timed } from "../lib/format";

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
  if (!credits) return "unread";
  if (!credits.out_of_credit) return "ready";
  switch (credits.why_out) {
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
      return credits.free ? "free_out" : "out";
    default:
      return "out";
  }
}

/** Whether the account can't run without its plan. */
export function needsPlan(at: Standing): at is "start" | "come_back" {
  return at === "start" || at === "come_back";
}

/**
 * On the free tier, what stands in the chat box's place while the day's free
 * credits are spent or paused, or the account is below zero: why, and the
 * controls for what those words offer, an email address and the plan.
 */
export interface FreeOut {
  why: string;
  email: boolean;
  plan: boolean;
}

/**
 * What replaces the composer. With no words the box stays and the core
 * refuses the send. Cloud's spent computer stops no other home.
 */
export function freeLimitFor(
  credits: CreditsView | null,
  home: HomeKind | undefined,
): FreeOut | null {
  if (!credits || standing(credits) !== "free_out") return null;
  if (credits.why_out === "computer_spent" && home !== "cloud") {
    return null;
  }
  const lead = credits.free?.lead;
  const why = lead ? timed(lead) : credits.why_out_message;
  if (!why) return null;
  return {
    why,
    email: credits.why_out === "door",
    plan: credits.free?.offers_plan ?? false,
  };
}

/** Why the account is out of credit, in a few words, while it is. */
export function outWords({ out_of_credit, why_out }: CreditsView) {
  if (!out_of_credit) return null;
  switch (why_out) {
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

/**
 * The credit line always on screen: on the free tier, its own; else why
 * while out, else what the account may spend, the week's credits left and
 * the extra ones.
 */
export function creditLine(credits: CreditsView) {
  return credits.free?.line ?? outWords(credits) ?? credits.spendable;
}
