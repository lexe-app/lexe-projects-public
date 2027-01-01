/**
 * Stripe's pages, which open outside the app in the `BlankTab` of the
 * click that asked: a payment's, and the portal for the card and the
 * renewal.
 */

import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";

/** Stripe's page to open now: a payment's or the portal's, once ready. */
export function stripeUrl({ payment, portal }: CreditsView): string | null {
  if (payment?.state.kind === "ready") return payment.state.url;
  if (portal?.kind === "ready") return portal.url;
  return null;
}

/** Whether a page is coming, or open: what coming back checks. */
export function onStripe({ payment, portal }: CreditsView): boolean {
  const kind = payment?.state.kind ?? portal?.kind;
  return kind === "starting" || kind === "ready";
}

/**
 * Whether coming back to the app checks: a page on Stripe coming or open, or
 * the credit, while out of it with no payment shown, as a plan paid or
 * given elsewhere may have changed it.
 */
export function checksOnReturn(credits: CreditsView): boolean {
  return (
    onStripe(credits) ||
    (credits.summary?.standing.kind === "out" && !credits.payment)
  );
}

/** Whether what was asked for ended without a page to open. */
export function ended({ payment, portal }: CreditsView): boolean {
  const kind = payment?.state.kind ?? portal?.kind;
  return kind === "paid" || kind === "failed" || kind === "expired";
}
