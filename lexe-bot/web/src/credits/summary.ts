/** The top of the credit page, above its cards. */

import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { dollarWords, topUpCreditWords } from "../lib/client";

/**
 * What the credit page says first: why the account can spend nothing, while
 * it can't, or else what it may spend now, and where that comes from.
 */
export type Summary =
  | { kind: "out"; why: string }
  | { kind: "left"; left: string; from: string | null };

export function summary(credits: CreditsView): Summary {
  const why = credits.why_out_message;
  if (why) return { kind: "out", why };
  const left = `You have ${credits.spendable}`;
  return { kind: "left", left, from: credits.spendable_from };
}

/** What a credit is worth, as the core counts it, and what spends them. */
export function creditWorth(): string {
  return (
    `${topUpCreditWords(100)} are worth ${dollarWords(100)}. Credits pay ` +
    "for your agent's models and web searches, and for the time Cloud's " +
    "computer is awake and the data that it sends."
  );
}
