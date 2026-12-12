/**
 * A payment, as the panel in its button's place says it: on Stripe's page,
 * charged to the connected wallet, or by a Lightning invoice.
 */

import type {
  CreditsView,
  Intent,
  PaymentView,
} from "../../wasm/lexe_bot_wasm.js";
import { day, plural } from "../lib/format";
import { BlankTab } from "../lib/tab";
import { dispatch } from "../lib/views.svelte";

/** What starts something on Stripe. */
export type PayIntent = Extract<
  Intent,
  { kind: "plan_checkout" | "top_up" | "open_portal" }
>;

/** The blank tab of the click that asked, for the page to come. */
export const stripeTab = new BlankTab();

/** The top-up asked for last, which "Try again" asks for again. */
let lastTopUp: PayIntent | null = null;

/**
 * Asks for `intent` on a click: on Stripe's page, with a blank tab for it to
 * open in, or by the wallet or an invoice, which need none.
 */
export function pay(intent: PayIntent): void {
  if (intent.kind === "top_up") lastTopUp = intent;
  if (intent.kind === "open_portal" || intent.method === "card") {
    stripeTab.start();
  }
  dispatch(intent);
}

/** The intent that tries `payment` again, if this page still knows it. */
export function retry(payment: PaymentView): PayIntent | null {
  return payment.purpose === "plan"
    ? { kind: "plan_checkout", method: payment.method }
    : lastTopUp;
}

/** What a paid payment says: the plan's new end, or what a top-up added. */
export function paidWords(payment: PaymentView, now = Date.now()): string {
  if (payment.purpose === "top_up") return `Paid. ${payment.buys} added.`;
  if (payment.price === null) return "Payment method saved.";
  const until = payment.state.kind === "paid" && payment.state.paid_until;
  return until
    ? `Paid. The plan is paid until ${day(until * 1000, { now })}.`
    : "Paid.";
}

/** Where a payment's panel stands: by the plan, or by the credits. */
export function paymentFor(
  { payment }: CreditsView,
  purpose: PaymentView["purpose"],
): PaymentView | null {
  return payment?.purpose === purpose ? payment : null;
}

/** What the open page's hint says comes next: a payment, or a method saved. */
export function readyHint(payment: PaymentView): string {
  return payment.price === null
    ? "This updates when your payment method is saved."
    : "This updates when the payment is done.";
}

/** What shows while `payment` starts: Stripe's page opening, or else. */
export function startingLine(payment: PaymentView | null): string {
  const stripe = !payment || payment.method === "card";
  return stripe ? "Opening Stripe…" : "Starting…";
}

/** While the wallet is charged: the charge, and its sats once known. */
export function chargingLines({ sats }: PaymentView): string[] {
  const known = sats === null ? [] : [plural(sats, "sat")];
  return ["Charging your wallet…", ...known];
}

/** A charge with no answer: it may have gone through. */
export function unconfirmedLines(cantCheck: boolean): string[] {
  const lines = [
    "lexe.bot didn't answer, so this charge may or may not have gone " +
      "through. Checking again never charges twice.",
  ];
  if (cantCheck) lines.push("This stays until your credit can be read again.");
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
