/**
 * A top-up's amount, as the user types it in dollars: the one place the web
 * reads money, to send the core its cents. Every amount it shows is the
 * core's words.
 */

import type { OfferView, PayMethod } from "../../wasm/lexe_bot_wasm.js";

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
 * A top-up's button for `method`, at `price` once the amount is allowed:
 * `Pay $25` by card, from the wallet, or by a Lightning invoice. None for a
 * method the web doesn't offer.
 */
export function payLabel(method: PayMethod, price: string | null) {
  switch (method) {
    case "card":
      return price ? `Pay ${price}` : "Pay";
    case "wallet":
      return "Pay from wallet";
    case "invoice":
      return "Pay a Lightning invoice";
    default:
      return null;
  }
}
