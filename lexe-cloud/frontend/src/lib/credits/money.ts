/** Amounts as the credits section shows them. */

import type { Prices } from "./api";

declare const __PRICES__: Prices;

/**
 * The backend's default prices, built in (`vite.config.ts`), for the
 * landing page, which is prerendered without the API.
 */
export const DEFAULT_PRICES: Prices = __PRICES__;

/** What data sent counts, wherever its price is given. */
export const DATA_SENT_NOTE =
  "Data sent is everything your desktop sends out, its screen included. What it receives is free.";

/** Cents as dollars: `$5.00`, or `-$0.05` for a charge. */
export function usd(cents: number): string {
  const sign = cents < 0 ? "-" : "";
  const abs = Math.abs(cents);
  const dollars = Math.floor(abs / 100).toLocaleString("en-US");
  return `${sign}$${dollars}.${String(abs % 100).padStart(2, "0")}`;
}

/** Whole sats, grouped: `5,000 sats`. */
export function sats(sats: number): string {
  return `${sats.toLocaleString("en-US")} sats`;
}

/**
 * Dollars as typed, in cents: `5.5` and `$5.50` are 550, and `1,000` is
 * 100000. `undefined` unless it's a whole number of cents.
 */
export function parseUsd(text: string): number | undefined {
  const trimmed = text.replace(/[$,\s]/g, "");
  if (!/^\d+(\.\d{1,2})?$/.test(trimmed)) return undefined;
  const [dollars, fraction = ""] = trimmed.split(".");
  return Number(dollars) * 100 + Number(fraction.padEnd(2, "0"));
}

/** As `parseUsd`, but negative after a `-`: `-$5` is -500. */
export function parseSignedUsd(text: string): number | undefined {
  const trimmed = text.trim();
  const negative = trimmed.startsWith("-");
  const cents = parseUsd(negative ? trimmed.slice(1) : trimmed);
  return negative && cents !== undefined ? -cents : cents;
}

/** A price: `10¢` under a dollar, else as `usd`. */
export function price(cents: number): string {
  return cents < 100 ? `${cents}¢` : usd(cents);
}

/** The prices, as one line: data sent only once it has a price. */
export function priceList(prices: Prices): string {
  const list = [
    `${price(prices.awake_hour_cents)} an hour awake`,
    `${price(prices.disk_gb_month_cents)} a GB-month of disk`,
  ];
  if (prices.data_gb_cents) {
    list.push(`${price(prices.data_gb_cents)} a GB sent`);
  }
  return list.join(", ");
}
