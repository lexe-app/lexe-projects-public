/** What the credits section says of refills from a connected Lexe wallet. */

import { date } from "../format";
import type { ConnectedWallet, ConnectFlow, Refill } from "./api";
import { usd } from "./money";

/**
 * Whether the Lexe app could be on this device: iOS, iPadOS or Android. As
 * on bitcoinrouter.ai's connect page.
 */
export function isMobileOs(): boolean {
  const ua = navigator.userAgent;
  return (
    /Android|iPhone|iPad|iPod/.test(ua) ||
    // iPadOS Safari reports itself as a Mac.
    (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)
  );
}

/** The credit below which a refill is due: half the target, in cents. */
export function refillBelow(targetCents: number): number {
  return Math.ceil(targetCents / 2);
}

/** When a refill is due, and what it brings credit back to. */
export function refillRule(targetCents: number): string {
  const below = usd(refillBelow(targetCents));
  return `When your credit falls below ${below}, your Lexe wallet tops it up to ${usd(targetCents)}.`;
}

/**
 * Whether a refill is due or being paid, as the section sees it: one is due
 * when credit is below half the target.
 */
export function refilling(
  wallet: ConnectedWallet,
  balanceCents: number,
): boolean {
  if (!wallet.refills_on) return false;
  const due = balanceCents < refillBelow(wallet.target_cents);
  return due || wallet.last_refill?.state === "pending";
}

/** The latest refill, and how it went. */
export function lastRefillText(refill: Refill): string {
  const amount = usd(refill.cents);
  switch (refill.state) {
    case "pending":
      return `Refilling ${amount} from your wallet…`;
    case "paid":
      return `Last refill: ${amount}, on ${date(refill.created_at)}.`;
    case "expired":
      return `The last refill, ${amount} on ${date(refill.created_at)}, wasn't paid.`;
  }
}

/**
 * `text` ended as a sentence, as a wallet's quoted words don't end one:
 * `Your wallet says: "Wallet is empty"`.
 */
export function sentence(text: string): string {
  return /[.!?]["”]?$/.test(text) ? text : `${text}.`;
}

/** Why a flow didn't connect. */
export function flowText(flow: ConnectFlow): string {
  if (flow.state === "expired") return "This request expired.";
  return sentence(flow.detail ?? "You declined in the Lexe app.");
}
