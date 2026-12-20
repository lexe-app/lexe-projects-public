/** The ledger as the credits section lists it. */

import { date, utcDay } from "../format";
import type { LedgerEntry, TopupProvider } from "./api";

/** How the app names each provider. */
export const PROVIDER_NAMES: Record<TopupProvider, string> = {
  fake: "Fake money",
  stripe: "Card",
  lexe: "Lightning",
  nwc: "Nostr Wallet Connect",
};

/** What the list calls an entry. */
export function label(entry: LedgerEntry): string {
  switch (entry.kind) {
    case "topup":
      // A refill's says the connected wallet paid it.
      if (entry.note) return entry.note;
      return entry.provider
        ? `Top-up (${PROVIDER_NAMES[entry.provider]})`
        : "Top-up";
    case "usage":
      return entry.note ?? "Usage";
    case "adjustment":
      return entry.note ? `Adjustment: ${entry.note}` : "Adjustment";
  }
}

/** When an entry was: for usage, a day's sum, that UTC day; else its time. */
export function when(entry: LedgerEntry): string {
  return entry.kind === "usage"
    ? utcDay(entry.created_at)
    : date(entry.created_at);
}
