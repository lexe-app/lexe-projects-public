/** How the credit page shows the account's credit history. */

import type {
  CreditEntryView,
  CreditHistoryView,
  CreditKind,
  DrawnFrom,
} from "../../wasm/lexe_bot_wasm.js";
import { day, dayAndTime } from "../lib/format";

const KINDS: Record<CreditKind, string> = {
  payment: "Plan",
  top_up: "Credit purchase",
  adjustment: "Adjustment",
  compute: "Cloud's computer",
  models: "Models",
  web_search: "Web search",
  other: "Other",
};

/**
 * How many entries the history shows at first, so that the page stays short
 * for someone who didn't come for it; "Load more" then shows the whole page
 * that was read, and the next pages after that.
 */
export const FIRST_ENTRIES = 4;

/**
 * What the history shows in place of its rows, if anything: the first page
 * on its way, the first page failed, or no entries at all.
 */
export type HistoryState = "loading" | "failed" | "empty" | "entries";

export function historyState(history: CreditHistoryView | null): HistoryState {
  if (history?.entries.length) return "entries";
  if (!history || history.loading) return "loading";
  return history.error ? "failed" : "empty";
}

/**
 * What the kinds of charge are, under the history's heading, with what a
 * web search costs where the offer says.
 */
export function kindsNote(searchPrice: string | null): string {
  const each = searchPrice === null ? "" : `, ${searchPrice} each`;
  return (
    "Cloud's computer is the time that the computer is awake, and the data " +
    "that it sends. Models is what the AI models charge for your agent's " +
    `replies, and what your agent's web searches cost${each}.`
  );
}

/** What an entry was: `Plan`, `Cloud's computer`. */
export function entryLabel(entry: CreditEntryView): string {
  return KINDS[entry.kind];
}

/**
 * When an entry was: for a day's sum, that UTC day, said as one, `Nov 12,
 * UTC`; else its local date and time, `Nov 12, 9:14 AM`.
 */
export function entryWhen(entry: CreditEntryView, now = Date.now()): string {
  const at = entry.at * 1000;
  if (entry.day) return `${day(at, { utc: true, now })}, UTC`;
  return dayAndTime(at, { now });
}

/** What a row says where its amount stands, beside it and under it. */
export interface EntryAmount {
  amount: string;
  /** What saved credits bought paid. */
  paid: string | null;
  under: string | null;
}

export function entryAmount(
  entry: CreditEntryView,
  now = Date.now(),
): EntryAmount {
  switch (entry.kind) {
    // A payment for the plan buys no credit: what it paid stands in the
    // amount's place, and the months it bought under it.
    case "payment": {
      const months = entry.period;
      const date = (at: number) => day(at * 1000, { now });
      return {
        amount: entry.paid ?? "",
        paid: null,
        under: months && `${date(months.from)} – ${date(months.to)}`,
      };
    }
    case "top_up":
      return {
        amount: entry.amount ?? "",
        paid: entry.paid,
        under: owed(entry),
      };
    default:
      return {
        amount: entry.amount ?? entry.paid ?? "",
        paid: null,
        under: drawnFrom(entry.from) ?? owed(entry),
      };
  }
}

/** What part of a credit paid what was owed, if any did. */
function owed(entry: CreditEntryView): string | null {
  return entry.owed && `${entry.owed} paid what was owed`;
}

/** Where a day's charge came from, unless it was all the credits. */
function drawnFrom(from: DrawnFrom | null): string | null {
  switch (from?.kind) {
    case "allowance":
      return "from weekly credits";
    case "both":
      return `from weekly credits, and ${from.credits} from saved credits`;
    default:
      return null;
  }
}
