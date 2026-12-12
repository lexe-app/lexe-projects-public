/**
 * A card top-up through Stripe's page, which returns to `/app?checkout=done`
 * or `?checkout=cancelled`. The tab keeps the top-up as it leaves for
 * Stripe's page and takes it back as it loads, and the credits card on the
 * page it was started on resumes it.
 */

import { navigate, router } from "../router.svelte";

/** A Stripe top-up this tab left for Stripe's page. */
interface StripeTopup {
  id: number;
  /** The page it was started on, whose card resumes it. */
  path: string;
}

/** Where this tab keeps its `StripeTopup`, as JSON. */
const STRIPE_TOPUP_KEY = "lexe-cloud.stripe-topup";

/** The top-up Stripe's page returned as done, until its card resumes it. */
let returned: StripeTopup | null = null;

/** Keeps top-up `id`, started on this page, for its return from Stripe. */
export function keepStripeTopup(id: number): void {
  const kept: StripeTopup = { id, path: router.path };
  sessionStorage.setItem(STRIPE_TOPUP_KEY, JSON.stringify(kept));
}

/**
 * Back from Stripe's page, takes the kept top-up out of session storage and
 * goes to the page it was started on, without the query, whether or not
 * that page's card ever resumes it.
 */
export function takeStripeReturn(): void {
  const checkout = new URLSearchParams(location.search).get("checkout");
  if (!checkout) return;
  const stored = sessionStorage.getItem(STRIPE_TOPUP_KEY);
  sessionStorage.removeItem(STRIPE_TOPUP_KEY);
  const kept: StripeTopup | null = stored ? JSON.parse(stored) : null;
  returned = checkout === "done" ? kept : null;
  navigate(kept?.path ?? location.pathname, { replace: true });
}

/** The top-up back from Stripe's page, once, for the card on its page. */
export function resumeStripeTopup(): number | null {
  if (returned?.path !== router.path) return null;
  const { id } = returned;
  returned = null;
  return id;
}

/**
 * Forgets the top-up back from Stripe's page. A page calls it once it no
 * longer needs credit, as when its desktop wakes, so that a card it shows
 * later, for credit run out since, doesn't resume it.
 */
export function forgetStripeReturn(): void {
  returned = null;
}
