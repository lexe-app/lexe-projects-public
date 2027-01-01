// Twin of app/lib/credits_simple.dart. Keep the wording in sync.

import type { CreditsSummary } from "../../wasm/lexe_bot_wasm.js";
import { day, plural, time } from "../lib/format";

/** Shown when the cloud computer is out of credits but chat can continue. */
export const cloudComputerNotice =
  "Your cloud computer is out of credits. Chat can continue without it.";

/** Gives the refill time in the local calendar. */
export function refillWhen(at: number, now = Date.now()): string {
  const ms = at * 1000;
  const refill = new Date(ms).toDateString();
  const today = new Date(now);
  if (refill === today.toDateString()) return `at ${time(ms)}`;

  today.setDate(today.getDate() + 1);
  const date = refill === today.toDateString() ? "tomorrow" : day(ms, { now });
  return `${date} at ${time(ms)}`;
}

/** Shows the available credits or whether they have run out. */
export function balanceLine({ left, standing }: CreditsSummary): string {
  if (standing.kind === "out") return "Out of credits";
  if (left === 0) return "Under 1 credit left";
  return `${standing.kind === "low" ? "Only " : ""}${plural(left, "credit")} left`;
}

/** Says when the weekly or daily credits refill, if they do. */
export function refillLine(
  { refill, saved, standing }: CreditsSummary,
  now = Date.now(),
): string | null {
  if (!refill) return null;
  const when = refillWhen(refill.at, now);
  if (refill.kind === "weekly") return `Weekly credits refill ${when}`;
  if (standing.kind === "out" && standing.why === "day_spent") {
    return `More ${when}`;
  }
  const amount = refill.credits.toLocaleString("en");
  const lead = saved > 0 ? "Daily credits go back to" : "Back to";
  return `${lead} ${amount} ${when}`;
}

/** Explains why credits or a plan are needed to continue. */
export function outReason(summary: CreditsSummary, now = Date.now()): string {
  const { standing, daily_credits, owed, plan } = summary;
  if (standing.kind !== "out") return "";
  switch (standing.why) {
    case "day_spent": {
      const refill = refillLine(summary, now);
      return refill ? `${refill}.` : "Today's credits are used up.";
    }
    case "used_up": {
      const refill = refillLine(summary, now);
      return refill ? `${refill}.` : "This week's credits are used up.";
    }
    case "below_zero":
      return owed > 0
        ? `Your balance is ${plural(owed, "credit")} below zero.`
        : "Your balance is below zero.";
    case "no_plan":
      return "You need a plan to start a chat.";
    case "door":
      return daily_credits
        ? `Add an email address to get ${daily_credits.toLocaleString("en")} free credits each day.`
        : "Add an email address to use free credits.";
    case "sign_in":
      return "Your free credits were paused while you were away.";
    case "computer_spent":
      return "Your cloud computer is out of credits.";
    case "lapsed":
      return plan.kind === "payment_due"
        ? "Your plan is paused because payment is due."
        : "Your plan has lapsed.";
    case "ended":
      return "Your plan has ended.";
    case "broken":
      return "Your plan has ended and your cloud computer is gone.";
    case "retrying":
      return "Your plan is paused while Apple retries your payment.";
    case "unknown":
      return "Chat is unavailable because of a credit or plan problem.";
  }
}

/** Gives the reason shown where credits or a plan prevent a chat. */
export function composerLimit(
  summary: CreditsSummary,
  now = Date.now(),
): string {
  const reason = outReason(summary, now);
  const standing = summary.standing;
  return standing.kind === "out" &&
    (standing.why === "day_spent" || standing.why === "used_up")
    ? `Out of credits. ${reason}`
    : reason;
}
