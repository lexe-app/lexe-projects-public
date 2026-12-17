/**
 * The plan block: where the plan stands, in words, and what the user may
 * do about it. One plan, a month at a time: the cloud computer, its storage
 * and a weekly allowance, shown as a bar, what is left and a reset time.
 */

import type {
  AllowanceView,
  CreditsView,
  Intent,
  OfferView,
  PayMethod,
  PlanView,
} from "../../wasm/lexe_bot_wasm.js";
import { day, dayAndTime } from "../lib/format";

/** The block's button, and what it sends. */
export interface PlanAction {
  label: string;
  intent: Extract<
    Intent,
    { kind: "plan_checkout" | "open_portal" | "set_renewal" }
  >;
  /** A line beside it, on what happens without it. */
  note?: string;
  /** The one sentence it is confirmed by first, if any. */
  confirm?: string;
}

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

export interface PlanBlock {
  /** Its sentences, in order. */
  lines: string[];
  /** The plan on offer, if the account has none to renew or come back to. */
  offer: PlanOffer | null;
  /**
   * Its buttons: resuming the renewal, then by card, or Stripe's portal,
   * then from the wallet, then stopping the renewal.
   */
  actions: PlanAction[];
}

/**
 * The plan block, from `credits`: its words by the plan, its buttons by
 * `can`.
 */
export function planBlock(credits: CreditsView, now = Date.now()): PlanBlock {
  // `can.plan` is `start` for a plan this version can't read, too.
  if (credits.plan?.state === "unknown") {
    const lines = ["Update lexe.bot to see the plan."];
    return { lines, offer: null, actions: [] };
  }
  const date = (at: number) => day(at * 1000, { now });
  const starts = !credits.plan || credits.plan.state === "broken";
  return {
    lines: planLines(credits, date),
    offer: starts ? planOffer(credits.offer) : null,
    actions: planActions(credits, date),
  };
}

/** The plan to start, from `offer`. */
function planOffer(offer: OfferView): PlanOffer {
  const { plan_price: price, plan_free_months: free } = offer;
  const cancel = "Cancel any time.";
  return {
    price,
    covers: free === 0 ? "a month" : `for your first ${months(free)} months`,
    after: free === 0 ? cancel : `Then ${price} a month. ${cancel}`,
    includes: [
      "Your own cloud computer, storage included",
      `${offer.allowance} to use each week`,
    ],
  };
}

/** Where the plan stands, if the account has had one. */
function planLines(
  { plan, offer }: CreditsView,
  date: (at: number) => string,
): string[] {
  const first = firstMonths(offer);
  if (!plan) return [];
  const ended = `The plan ended on ${date(plan.paid_until)}.`;
  switch (plan.state) {
    case "broken":
      return [ended];
    case "lapsed": {
      const back = plan.comeback;
      if (!back) return [ended];
      return [
        `${ended} Pay ${back.price} to come back: that covers it until ` +
          `${date(back.paid_until)}.${first}`,
        `Pay by ${date(back.breaks_at)} to keep your computer and its files.`,
      ];
    }
    case "active":
    case "unknown": {
      const { plan_price: price, allowance } = offer;
      const terms = `${price} a month, with ${allowance} each week.${first}`;
      const until = date(plan.paid_until);
      if (plan.renewal === "ends") return [`Ends on ${until}`, terms];
      if (!plan.renews_by) {
        const paid = plan.method === "comp" ? "Free" : "Paid";
        return [`${paid} until ${until}`, terms];
      }
      const from = plan.renews_by === "wallet" ? " from your wallet" : "";
      return [`Renews on ${until}${from}`, terms];
    }
  }
}

/**
 * The months free with a first payment, said after a price's line, if the
 * offer has any.
 */
function firstMonths({ plan_free_months: free }: OfferView): string {
  if (free === 0) return "";
  return ` Your first ${months(free)} months for the price of one.`;
}

/** How many months a first payment buys with `free` free ones, in words. */
function months(free: number): string {
  return free === 1 ? "two" : `${free + 1}`;
}

/**
 * What the user may do about the plan: resume its renewal, as
 * `plan.renewal` says, then, as `can.plan` says, a button for each way
 * `can.plan_by` may pay, and Stripe's portal for a card's renewal, then,
 * rarely wanted, stop its renewal.
 */
function planActions(
  { plan, can }: CreditsView,
  date: (at: number) => string,
): PlanAction[] {
  const by =
    (method: PayMethod) =>
    (label: string, note?: string): PlanAction | null =>
      can.plan_by.includes(method)
        ? { label, intent: { kind: "plan_checkout", method }, note }
        : null;
  const card = by("card");
  const wallet = by("wallet");
  const renews =
    "Nothing is charged now. The wallet pays for each month from " +
    (plan ? date(plan.paid_until) : "then");
  const resume: PlanAction | null =
    plan?.renewal === "ends"
      ? {
          label: "Resume renewal",
          intent: { kind: "set_renewal", renews: true },
        }
      : null;
  const stop: PlanAction | null =
    plan?.renewal === "renews"
      ? {
          label: "Stop renewal",
          intent: { kind: "set_renewal", renews: false },
          confirm: `The plan runs until ${date(plan.paid_until)}, then ends.`,
        }
      : null;
  const actions = (() => {
    switch (can.plan) {
      case "start":
        return [card("Start the plan"), wallet("Start the plan from wallet")];
      case "come_back": {
        const price = plan?.comeback?.price;
        const pay = price ? `Pay ${price}` : "Pay";
        return [card(pay), wallet(`${pay} from wallet`)];
      }
      case "add_card":
        // Without a card, what can resume the renewal is the wallet, which
        // the renewal's control resumes.
        if (plan?.renewal === "ends") return [card("Add a card")];
        return [
          plan?.renews_by === "wallet"
            ? card("Renew by card instead")
            : card("Add a card", "The plan ends then unless a card is added."),
          wallet("Renew from wallet", `${renews}.`),
        ];
      case "manage": {
        const portal = { kind: "open_portal" } as const;
        return [
          { label: "Manage on Stripe", intent: portal },
          wallet(
            "Renew from wallet instead",
            `${renews}, and the renewal on Stripe ends.`,
          ),
        ];
      }
    }
  })();
  return [resume, ...actions, stop].filter((action) => action !== null);
}

/**
 * The line by a new chat's greeting while a plan Lexe gave is in force and
 * the account has no chat yet, `freeTimeEnding`'s in its last days; null
 * otherwise.
 */
export function freeTimeLine(
  plan: PlanView | null,
  chats: number,
  now = Date.now(),
): string | null {
  if (chats > 0 || plan?.state !== "active" || plan.method !== "comp") {
    return null;
  }
  const until = day(plan.paid_until * 1000, { now });
  return (
    freeTimeEnding(plan, now) ?? `lexe.bot is free for you until ${until}.`
  );
}

/** How many days before its end a plan Lexe gave says it is ending. */
const FREE_TIME_ENDING_DAYS = 7;

/**
 * In the last `FREE_TIME_ENDING_DAYS` days of a plan Lexe gave that no card
 * or wallet can renew, the line that says when it ends; null otherwise. Its
 * days are the device's, by its clock in its zone, as `day` dates them.
 */
export function freeTimeEnding(
  plan: PlanView | null,
  now = Date.now(),
): string | null {
  if (
    plan?.state !== "active" ||
    plan.method !== "comp" ||
    plan.renews_by ||
    plan.renewal
  ) {
    return null;
  }
  const at = plan.paid_until * 1000;
  const left = daysUntil(at, now);
  if (left < 0 || left > FREE_TIME_ENDING_DAYS) return null;
  const ends = left === 0 ? "today" : day(at, { now });
  return `Your free time ends ${ends}. Add a card to keep going.`;
}

/**
 * The allowance's line under its bar: how much is left, or what is owed past
 * it, and when it resets, by day and time in the user's zone.
 */
export function allowanceLine(allowance: AllowanceView, now = Date.now()) {
  const at = allowance.resets_at * 1000;
  const reset = dayAndTime(at, { now });
  if (allowance.over) {
    return `Over by ${allowance.over}, paid first from the next allowance · ${reset}`;
  }
  return allowance.used_up
    ? `Used up · resets ${reset}`
    : `${allowance.left} of ${allowance.size} credits left · resets ${reset}`;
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

/** Whether `action` stops the renewal, which shows plain. */
export function stopsRenewal({ intent }: PlanAction): boolean {
  return intent.kind === "set_renewal" && !intent.renews;
}
