/** The amount for a credit purchase. */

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
 * Whether an existing credit purchase can proceed on this plan.
 */
export function extraActive({ plan }: CreditsView): boolean {
  const standing = plan?.standing;
  return (
    standing?.kind === "active" ||
    (standing?.kind === "due" && !standing.due.paused)
  );
}
