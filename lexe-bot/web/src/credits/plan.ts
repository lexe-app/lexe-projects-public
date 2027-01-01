/**
 * The Plan panel's words: the plan on offer; where a plan stands, and what
 * is due; when it ended, and what restarting it costs; and its two
 * settings, the payment method and the renewal. One plan, a month at a
 * time: the cloud computer, its storage, and credits each week. And the
 * lines under the weekly and the extra credits, at the top of Credits.
 */

import type {
  AllowanceView,
  ComebackView,
  CreditsPlan,
  CreditsRefill,
  CreditsSummary,
  CreditsView,
  DueView,
  HomeView,
  OfferView,
  PlanFailureView,
} from "../../wasm/lexe_bot_wasm.js";
import { day, dayAndTimeOnOneLine, dayOnOneLine, time } from "../lib/format";
import { planPayer, renews } from "./methods";
import { refillWhen } from "./simple";
import { extraActive } from "./topUp";
import { reason } from "./wallet";

/** The day `at` (unix seconds) falls on, kept on one line: `Jan 5, 2027`. */
export function date(at: number, now = Date.now()): string {
  return dayOnOneLine(at * 1000, { now });
}

/** Its day and time, each kept on one line: `Dec 17, 9:00 AM`. */
export function dateTime(at: number, now = Date.now()): string {
  return dayAndTimeOnOneLine(at * 1000, { now });
}

/**
 * Which of its views the panel shows: the plan on offer, without one or
 * once it broke; where it stands while paid for, due, or retried by Apple;
 * that it ended, to restart it; or that this version can't read it.
 */
export type PlanKind = "none" | "subscribed" | "ended" | "unknown";

export function planKind({ plan }: CreditsView): PlanKind {
  switch (plan?.standing.kind) {
    case undefined:
    case "broken":
      return "none";
    case "active":
    case "due":
    case "retrying":
      return "subscribed";
    case "ended":
      return "ended";
    case "unknown":
      return "unknown";
  }
}

/** What a plan this version can't read says. */
export const UNKNOWN_PLAN = "Update lexe.bot to see the plan.";

/** What the plan is and costs, for an account to start it. */
export interface PlanOffer {
  /** What is paid now: `$25`. */
  price: string;
  /** What `price` pays for: `a month`, or the first months. */
  covers: string;
  /** What is paid after that, and how it ends. */
  after: string;
  /** What the plan includes, a line each. */
  includes: string[];
}

/** The plan to start, from `offer`. */
export function planOffer(offer: OfferView): PlanOffer {
  const { plan_price: price, plan_free_months: free } = offer;
  const cancel = "Cancel any time.";
  return {
    price,
    covers: free === 0 ? "a month" : `for your first ${months(free)} months`,
    after: free === 0 ? cancel : `Then ${price} a month. ${cancel}`,
    includes: [
      "Your own cloud computer, storage included",
      `${offer.allowance} each week. We use these credits before your ` +
        "extra credits. Unused weekly credits don't roll over.",
    ],
  };
}

/**
 * Over the offer, once a plan broke: when it ended and, where the cloud
 * home's computer was deleted since and `full`, when that was. Null
 * without one.
 */
export function lastPlanLine(
  { plan }: CreditsView,
  homes: HomeView[],
  { full = true, now = Date.now() }: { full?: boolean; now?: number } = {},
): string | null {
  if (plan?.standing.kind !== "broken") return null;
  const ended = `Your last plan ended on ${date(plan.standing.on, now)}`;
  const cloud = homes.find((home) => home.kind === "cloud")?.state;
  if (!full || cloud?.kind !== "no_computer") return `${ended}.`;
  const deleted = date(cloud.deleted_at, now);
  return (
    `${ended}, and Cloud's computer was deleted on ${deleted}. Your ` +
    "chats are kept."
  );
}

/** An ended plan's words: its headline, why, and when its computer goes. */
export function endedWords(
  { on, free, comeback }: { on: number; free: boolean; comeback: ComebackView },
  now = Date.now(),
): { headline: string; why: string | null; deleted: string } {
  const ended = date(on, now);
  return {
    headline: free
      ? `Your free plan ended on ${ended}`
      : `Your plan ended on ${ended}`,
    why: free ? null : "You turned off renewal.",
    deleted:
      "Cloud's computer and files will be deleted on or after " +
      `${date(comeback.breaks_at, now)}, which can't be undone. Your chats ` +
      "won't be deleted.",
  };
}

/** Over the restart's buttons: what its price pays for, from today. */
export function restartHint(
  { price, paid_until }: ComebackView,
  offer: OfferView,
  now = Date.now(),
): string {
  const until = date(paid_until, now);
  const pays = `${price} pays for the plan from today until ${until}.`;
  return `${pays}${firstMonths(offer)}`;
}

/** Where a plan stands, first: while paid for, due, or retried by Apple. */
export function headline(credits: CreditsView, now = Date.now()): string {
  const standing = credits.plan?.standing;
  if (standing?.kind === "retrying") {
    return `Paused since ${date(standing.since, now)}`;
  }
  if (standing?.kind === "due") {
    const { due } = standing;
    if (due.paused) return `Paused since ${date(due.grace_until, now)}`;
    // Its payment is under way, as none failed yet.
    if (!due.failure) return `Renews on ${date(due.since, now)}`;
    return `Payment due since ${date(due.since, now)}`;
  }
  if (standing?.kind !== "active") return "";
  const until = date(standing.until, now);
  if (appleRenews(credits)) return `Renews on ${until}`;
  // Its renewal is off at Apple, and nothing else renews it.
  if (credits.plan?.apple === "ends" && !renews(credits)) {
    return `Ends on ${until}`;
  }
  // Nothing to renew it with, it is paid, or free, until then.
  if (!planPayer(credits)) {
    return `${standing.free ? "Free" : "Paid"} until ${until}`;
  }
  return `${renews(credits) ? "Renews" : "Ends"} on ${until}`;
}

/** What a held plan costs and includes. */
export function termsLine({ summary, offer }: CreditsView): string {
  const price = summaryPlanPrice(summary);
  if (price === null) return `The plan includes ${offer.weekly}.`;
  return (
    `The plan is ${price} a month, and includes ` +
    `${offer.weekly}.${firstMonths(offer)}`
  );
}

/** The summary's monthly price when the web can display it. */
export function summaryPlanPrice(
  summary: CreditsSummary | undefined,
): string | null {
  const price = summary?.plan_price;
  return price?.kind === "usd" ? price.amount : null;
}

/** A plan's status in a word or two, and the tone of its pill. */
export function planStatus(plan: CreditsPlan): {
  word: string;
  tone: "" | "ok" | "warn";
} {
  switch (plan.kind) {
    case "free":
      return { word: "Free", tone: "" };
    case "no_plan":
      return { word: "No plan", tone: "" };
    case "renews":
    case "ends":
    case "complimentary":
      return { word: "Active", tone: "ok" };
    case "payment_due":
      return plan.paused
        ? { word: "Paused", tone: "warn" }
        : { word: "Payment due", tone: "warn" };
    case "apple_retrying":
      return { word: "Paused", tone: "warn" };
    case "ended":
    case "broken":
      return { word: "Ended", tone: "" };
    case "unknown":
      return { word: "Unknown", tone: "" };
  }
}

/** A plan's payment that is due, as its card says it. */
export interface DueCard {
  /** `bad` once paused, else `warn`. */
  tone: "warn" | "bad";
  heading: string;
  /** Why it failed, when it is tried again, and whether it was just now. */
  said: string[];
  /** What follows, and when. */
  after: string;
}

/**
 * The card of a plan that is due, once a try failed or it is paused; null
 * while its first payment is under way. `tried` says that "Retry now"
 * failed just now.
 */
export function dueCard(
  due: DueView,
  tried: boolean,
  now = Date.now(),
): DueCard | null {
  const { failure, paused } = due;
  if (!failure && !paused) return null;
  const said = failure ? failureLines(failure, now) : [];
  if (tried) said.push("We tried just now.");
  return {
    tone: paused ? "bad" : "warn",
    heading: failure
      ? failureHeading(failure)
      : `Your ${due.price} payment hasn't gone through.`,
    said,
    after: paused
      ? "Your agent can't run until the plan is paid. Pay by " +
        `${date(due.breaks_at, now)}, or Cloud's computer and files will be ` +
        "deleted, which can't be undone. Your chats won't be deleted."
      : `Everything stays working until ${dateTime(due.grace_until, now)}.`,
  };
}

/** A failed try's heading: what it was, and by which wallet or the card. */
export function failureHeading({ wallet, price }: PlanFailureView): string {
  return wallet
    ? `Your ${price} payment from ${wallet} didn't go through.`
    : `Your ${price} card payment didn't go through.`;
}

/** Why a try failed, if said, and when it is tried again, if it is. */
function failureLines(failure: PlanFailureView, now: number): string[] {
  const next = failure.next_attempt_at;
  return [
    ...reason(failure.why),
    next === null
      ? "We've stopped trying by ourselves."
      : `We'll try again ${retryWhen(next, now)}.`,
  ];
}

/**
 * When a failed payment is tried again, its time kept on one line: `today
 * at 3:00 PM`, `tomorrow at 9:00 AM`, else `on Dec 20 at 9:00 AM`.
 */
export function retryWhen(at: number, now = Date.now()): string {
  const ms = at * 1000;
  const atTime = `at ${time(ms).replaceAll(" ", " ")}`;
  const days = daysUntil(ms, now);
  if (days === 0) return `today ${atTime}`;
  if (days === 1) return `tomorrow ${atTime}`;
  return `on ${date(at, now)} ${atTime}`;
}

/** Under the choice of the plan's method: when what is picked pays. */
export function methodHint(credits: CreditsView, now = Date.now()): string {
  const { plan, methods, summary } = credits;
  const standing = plan?.standing;
  if (standing?.kind === "due") {
    return (
      "The payment method you pick pays what is due now, and the months " +
      "after."
    );
  }
  // Renewal off stays so, unless the plan is free, which a pick renews.
  if (standing?.kind === "active" && !standing.renews && !standing.free) {
    if (methods.plan) return "Nothing is charged now, and renewal stays off.";
  }
  const until = standing?.kind === "active" ? standing.until : 0;
  const price = summaryPlanPrice(summary);
  const amount = price === null ? "" : ` ${price}`;
  return (
    "Nothing is charged now. The payment method you pick pays" +
    `${amount} on ${date(until, now)}.`
  );
}

/**
 * Under the renewal's switch: what pays and when, or when the plan ends;
 * while due, only a payment under way says what pays. While the plan has
 * Apple's subscription, Apple's renewal: {@link appleRenewalLine}.
 */
export function renewalLine(
  credits: CreditsView,
  now = Date.now(),
): string | null {
  const apple = appleRenewalLine(credits, now);
  if (apple) return apple;
  const standing = credits.plan?.standing;
  const payer = planPayer(credits);
  if (standing?.kind === "due") {
    const { due } = standing;
    if (due.failure || due.paused || !payer) return null;
    return `${payer.name} is paying ${due.price}.`;
  }
  if (standing?.kind !== "active") return null;
  const until = date(standing.until, now);
  if (!payer) return `Choose a payment method to keep the plan after ${until}.`;
  if (renews(credits)) {
    const price = summaryPlanPrice(credits.summary);
    const amount = price === null ? "" : ` ${price}`;
    return `${payer.name} pays${amount} on ${until}.`;
  }
  const kept =
    standing.breaks_at === null
      ? ""
      : " Cloud's computer and files are kept until " +
        `${date(standing.breaks_at, now)}.`;
  return `The plan ends on ${until}.${kept} Your chats won't be deleted.`;
}

// --- Apple --- //

/**
 * Apple's page of an Apple account's subscriptions, where a plan bought in
 * the iPhone app is cancelled or renewed.
 */
export const APPLE_SUBSCRIPTIONS =
  "https://apps.apple.com/account/subscriptions";

/** What the plan's method says while Apple renews it. */
export const APP_STORE_METHOD = "App Store";

/**
 * Whether Apple renews the plan: its subscription renews, or Apple tries
 * again a charge that failed, or it stands in a way this version doesn't
 * know. Nothing else may renew it meanwhile.
 */
export function appleRenews({ plan }: CreditsView): boolean {
  const apple = plan?.apple;
  return apple === "renews" || apple === "retrying" || apple === "unknown";
}

/**
 * What the renewal says while the plan has Apple's subscription, null
 * without one: that Apple renews it; or, its renewal off at Apple, that a
 * card or a wallet renews it after, or where to turn Apple's back on.
 */
export function appleRenewalLine(
  credits: CreditsView,
  now = Date.now(),
): string | null {
  const { plan } = credits;
  if (!plan?.apple) return null;
  if (plan.apple !== "ends") return "Renews through the App Store.";
  const payer = planPayer(credits);
  if (plan.standing.kind === "active" && payer && renews(credits)) {
    return (
      `Paid through Apple until ${date(plan.standing.until, now)}. After ` +
      `that ${payer.name} renews it.`
    );
  }
  return "Turn renewal back on in your App Store subscriptions.";
}

/**
 * Whether the renewal links to Apple's subscriptions, to cancel or renew
 * the plan there: while the plan has Apple's subscription, but for a card
 * or a wallet that renews it after, and Apple's retries, whose card links
 * to them.
 */
export function managesAtApple(credits: CreditsView): boolean {
  const apple = credits.plan?.apple;
  if (!apple || apple === "retrying") return false;
  return apple !== "ends" || !renews(credits);
}

/** The card of a plan whose charge Apple tries again; null otherwise. */
export function appleRetryCard(
  { plan }: CreditsView,
  now = Date.now(),
): DueCard | null {
  if (plan?.standing.kind !== "retrying") return null;
  const breaks = date(plan.standing.breaks_at, now);
  return {
    tone: "bad",
    heading: "The App Store couldn't renew your plan.",
    said: [
      "It is trying again. Check the payment method in your Apple account.",
    ],
    after:
      "Your agent can't run until the plan is renewed. If it isn't renewed " +
      `by ${breaks}, Cloud's computer and files will be deleted, which ` +
      "can't be undone. Your chats won't be deleted.",
  };
}

/** Turning renewal off while due ends the plan at once, once confirmed. */
export const END_NOW = {
  title: "End the plan now?",
  body:
    "The plan's paid time is over, so turning off renewal ends the plan at " +
    "once.",
  confirmLabel: "End the plan",
};

/**
 * The months free with a first payment, said after a price's line, if the
 * offer has any.
 */
function firstMonths({ plan_free_months: free }: OfferView): string {
  if (free === 0) return "";
  return ` You get your first ${months(free)} months for the price of one.`;
}

/** How many months a first payment buys with `free` free ones, in words. */
function months(free: number): string {
  return free === 1 ? "two" : `${free + 1}`;
}

/** The first chat's greeting while the account has complimentary time. */
export function freeTimeLine(
  credits: CreditsView | null,
  chats: number,
  now = Date.now(),
): string | null {
  if (chats > 0) return null;
  const plan = credits?.summary?.plan;
  if (plan?.kind === "renews" || plan?.kind === "ends") {
    const standing = credits?.plan?.standing;
    // The summary doesn't flag complimentary time on a plan with a payer.
    if (standing?.kind !== "active" || !standing.free) return null;
    return `lexe.bot is free for you until ${day(plan.at * 1000, { now })}.`;
  }
  if (plan?.kind !== "complimentary") return null;
  const ms = plan.until * 1000;
  const left = daysUntil(ms, now);
  if (left < 0) return null;
  const until = day(ms, { now });
  if (left > 7) return `lexe.bot is free for you until ${until}.`;
  const ends = left === 0 ? "today" : until;
  return `Your free plan ends ${ends}. Add a payment method to keep the plan.`;
}

/**
 * The line under this week's credits' bar: that they are used up or what is
 * owed past them, and when they refill, if `refill` promises it. Null where
 * there is nothing to say.
 */
export function weeklyLine(
  { over, used_up }: AllowanceView,
  refill: CreditsRefill | null,
  now = Date.now(),
): string | null {
  const said: string[] = [];
  if (over) said.push(`Over by ${over}, paid first from next week's credits.`);
  else if (used_up) said.push("Used up.");
  if (refill?.kind === "weekly") {
    said.push(`Refills ${refillWhen(refill.at, now)}.`);
  }
  return said.join(" ") || null;
}

/**
 * The line under the extra credits: when they are used, what they pay for on
 * Free, or when they can be used again. Null on Free if the core doesn't say.
 * Twin of `extraAbout` in app/lib/credits.dart.
 */
export function extraLine(credits: CreditsView): string | null {
  if (extraActive(credits)) {
    return "Used after weekly credits. They carry over from week to week.";
  }
  if (credits.free) return credits.free.balance;
  return credits.plan?.standing.kind === "due"
    ? "Extra credits are kept, and work again once the plan is paid."
    : "Extra credits are kept, and work again with a plan.";
}

/** The days from `now`'s date to `at`'s (both unix ms), in the local zone. */
function daysUntil(at: number, now: number): number {
  // Each date's midnight read as UTC's, so a change of the clocks in between
  // doesn't shorten or lengthen a day.
  const date = (ms: number) => {
    const local = new Date(ms);
    return Date.UTC(local.getFullYear(), local.getMonth(), local.getDate());
  };
  return (date(at) - date(now)) / 86_400_000;
}
