/**
 * A payment, as the panel in its button's place says it: on Stripe's page,
 * charged to a wallet, or by a Lightning invoice; and what it came to.
 */

import type {
  CreditsView,
  Intent,
  PaymentView,
} from "../../wasm/lexe_bot_wasm.js";
import { day, plural } from "../lib/format";
import { BlankTab } from "../lib/tab";
import { dispatch } from "../lib/views.svelte";
import { reason } from "./wallet";

/** What starts a payment, or Stripe's page for the card. */
export type PayIntent = Extract<
  Intent,
  {
    kind:
      | "pay_plan"
      | "buy_credits"
      | "set_plan_method"
      | "retry_plan"
      | "add_card"
      | "open_portal";
  }
>;

/** The blank tab of the click that asked, for the page to come. */
export const stripeTab = new BlankTab();

/**
 * Whether `intent` opens Stripe's page: the portal, a card to save, or a
 * payment by card. "Retry now" opens none, as the saved card pays it.
 */
export function opensStripe(intent: PayIntent, credits: CreditsView): boolean {
  switch (intent.kind) {
    case "open_portal":
    case "add_card":
      return true;
    case "pay_plan":
    case "buy_credits":
      return intent.by.kind === "card";
    case "set_plan_method":
      // A saved card is picked at once; else it is saved on Stripe's page.
      return intent.by.kind === "card" && !credits.methods.card;
    case "retry_plan":
      return false;
  }
}

/**
 * Asks for `intent` on a click: with a blank tab for Stripe's page to open
 * in, if one will.
 */
export function pay(intent: PayIntent, credits: CreditsView): void {
  if (opensStripe(intent, credits)) stripeTab.start();
  dispatch(intent);
}

/** What a paid payment says: the plan's new end, or what was bought. */
export function paidWords(payment: PaymentView, now = Date.now()): string {
  if (payment.purpose === "top_up") return `Paid. ${payment.buys} were added.`;
  if (payment.purpose === "card" || payment.price === null) {
    return "Your payment method is saved.";
  }
  const until = payment.state.kind === "paid" && payment.state.paid_until;
  return until
    ? `Paid. The plan is paid until ${day(until * 1000, { now })}.`
    : "Paid.";
}

/**
 * What a failed payment says, in red: what didn't go through, by which
 * wallet or the card, then why, if said.
 */
export function failureWords(payment: PaymentView): {
  heading: string;
  lines: string[];
} {
  const why = payment.state.kind === "failed" ? payment.state.why : null;
  return { heading: failedHeading(payment), lines: reason(why) };
}

function failedHeading({ purpose, method, price, wallet }: PaymentView) {
  if (purpose === "card") return "The card wasn't added.";
  const payment = price ? `Your ${price} payment` : "Your payment";
  if (method === "card") {
    return price
      ? `Your ${price} card payment didn't go through.`
      : "Your card payment didn't go through.";
  }
  if (method === "wallet" && wallet) {
    return `${payment} from ${wallet} didn't go through.`;
  }
  return `${payment} didn't go through.`;
}

/** What shows while `payment` starts: Stripe's page opening, or else. */
export function startingLine(payment: PaymentView | null): string {
  const stripe = !payment || payment.method === "card";
  return stripe ? "Opening Stripe…" : "Starting…";
}

/** While a wallet is charged: the charge, and its sats once known. */
export function chargingLines({ sats }: PaymentView): string[] {
  const known = sats === null ? [] : [plural(sats, "sat")];
  return ["Charging your wallet…", ...known];
}

/** A charge with no answer: it may have gone through. */
export function unconfirmedLines(cantCheck: boolean): string[] {
  const lines = [
    "lexe.bot's server didn't respond, so this charge may or may not have " +
      "gone through. Checking again never charges twice.",
  ];
  if (cantCheck) {
    lines.push(
      "This message stays until lexe.bot can check your credit again.",
    );
  }
  return lines;
}

/** What an invoice asks for: `2,500 sats ($25)`. */
export function invoiceAmount({ price }: PaymentView, sats: number): string {
  const amount = plural(sats, "sat");
  return price ? `${amount} (${price})` : amount;
}

/** The time left to pay an invoice, by the second: `9:59`. */
export function timeLeft(expiresAt: number, now = Date.now()): string {
  const left = Math.max(0, Math.ceil(expiresAt - now / 1000));
  const seconds = String(left % 60).padStart(2, "0");
  return `${Math.floor(left / 60)}:${seconds}`;
}

/** What an expired payment says: its invoice's, its charge's or its page's. */
export function expiredLine({ method }: PaymentView): string {
  switch (method) {
    case "invoice":
      return "This invoice expired unpaid.";
    case "wallet":
      return "This charge expired unpaid.";
    default:
      return "The payment page expired. Nothing was charged.";
  }
}
