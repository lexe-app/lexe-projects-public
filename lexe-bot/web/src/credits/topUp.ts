/**
 * Extra credits: bought once, used once the week's credits run
 * out, never expiring, and bought only while the plan is active. Their
 * amount, as the user types it in dollars, is the one place the web reads
 * money, to send the core its cents. Every amount it shows is the core's
 * words.
 */

import type { CreditsView, OfferView } from "../../wasm/lexe_bot_wasm.js";

/** The cents of `dollars` as typed, `25` or `25.50`; null if it isn't one. */
export function centsOf(dollars: string): number | null {
  const typed = dollars.trim();
  if (!/^\d+(\.\d{1,2})?$/.test(typed)) return null;
  return Math.round(Number(typed) * 100);
}

/** What the amount field starts at: the top-up the offer suggests. */
export function startingDollars(offer: OfferView): string {
  return String(offer.top_up_default_cents / 100);
}

/** Whether `cents` is a top-up the offer allows; the core checks again. */
export function allowed(cents: number | null, offer: OfferView): boolean {
  return (
    cents !== null &&
    cents >= offer.top_up_min_cents &&
    cents <= offer.top_up_max_cents
  );
}

/**
 * Whether extra credits can be spent and bought: the plan is paid for, or
 * due within its grace.
 */
export function extraActive({ plan }: CreditsView): boolean {
  const standing = plan?.standing;
  return (
    standing?.kind === "active" ||
    (standing?.kind === "due" && !standing.due.paused)
  );
}

/**
 * Whether extra credits show: while they may be bought, or any are left; on
 * the free tier, while the core says what they pay for, from one credit.
 */
export function showsExtra(credits: CreditsView): boolean {
  if (credits.free) return credits.free.balance !== null;
  return extraActive(credits) || credits.balance_micro > 0;
}

/**
 * Under their amount: what they are, or, while the plan can't spend them,
 * that they're kept.
 */
export function extraAbout(credits: CreditsView): string {
  if (extraActive(credits)) {
    return (
      "Extra credits are used once this week's credits run out, and never " +
      "expire."
    );
  }
  // On the free tier, what they pay for.
  if (credits.free?.balance) return credits.free.balance;
  return credits.plan?.standing.kind === "due"
    ? "Extra credits are kept, and work again once the plan is paid."
    : "Extra credits are kept, and work again with a plan.";
}

/** Out of credit for want of credits, as no plan or a lapsed one isn't. */
export function lacking(credits: CreditsView): boolean {
  return credits.out_of_credit && credits.balance_micro <= 0;
}
