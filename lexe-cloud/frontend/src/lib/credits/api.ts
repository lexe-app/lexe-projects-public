/**
 * The credits API under `/api/v1/credits`. The types mirror the credits
 * section of `lexe_cloud_core::api`; amounts are USD cents.
 */

import { request, type Timestamp } from "../api";

export type TopupProvider = "fake" | "stripe" | "lexe" | "nwc";

export interface Prices {
  awake_hour_cents: number;
  disk_gb_month_cents: number;
  /** Per GB, 10^9 bytes, a desktop sends. */
  data_gb_cents: number;
  /** Per hour a desktop's home is awake without it: a sponsor's price. */
  service_only_awake_hour_cents: number;
}

/** An entry, or in `Credits` a day's sum of a kind of usage. */
export interface LedgerEntry {
  /** The entry's id; a sum's latest entry's. */
  id: number;
  /** Positive for credit, negative for charges. */
  cents: number;
  kind: "topup" | "usage" | "adjustment";
  /** Who was paid, for a top-up. */
  provider: TopupProvider | null;
  note: string | null;
  /** A sum's latest entry's. */
  created_at: Timestamp;
}

export interface Credits {
  balance_cents: number;
  /**
   * The latest entries, newest first, with each UTC day's usage of a kind
   * summed into one, at its latest charge.
   */
  entries: LedgerEntry[];
  prices: Prices;
  /** The providers this deployment can take a top-up through. */
  providers: TopupProvider[];
  /** Whether the desktop sleeps until a top-up lets it wake. */
  sleeping_for_balance: boolean;
  /** Whether the account has paid a top-up since it was created. */
  topped_up: boolean;
  /** When the desktop's disk is deleted for want of credit, or when it was. */
  disk_expiry?: DiskExpiry;
}

/**
 * When the desktop's disk is deleted for want of credit, the balance having
 * reached zero at `ran_out_at`, unless credit is added first; or when it was,
 * `days` after, until the desktop's next disk is made.
 */
export type DiskExpiry =
  | { kind: "due"; ran_out_at: Timestamp; deletes_at: Timestamp }
  | {
      kind: "deleted";
      ran_out_at: Timestamp;
      deleted_at: Timestamp;
      days: number;
    };

/** How to pay a top-up, by its provider. */
export type Checkout =
  | { kind: "fake" }
  | { kind: "stripe"; url: string }
  | { kind: "lightning"; invoice: string; sats: number };

export interface Topup {
  id: number;
  provider: TopupProvider;
  cents: number;
  state: "pending" | "paid" | "expired";
  checkout: Checkout;
  created_at: Timestamp;
  /** When it can no longer be paid. */
  expires_at: Timestamp;
}

/** `TopupRequest::MIN_CENTS` and `MAX_CENTS`. */
export const MIN_TOPUP_CENTS = 100;
export const MAX_TOPUP_CENTS = 100_000;

export function getCredits(token: string): Promise<Credits> {
  return request("GET", "/credits", { token });
}

/** Starts a top-up of `cents`: what to pay, and how. */
export function startTopup(
  token: string,
  provider: TopupProvider,
  cents: number,
): Promise<Topup> {
  const body = { provider, cents };
  return request("POST", "/credits/topup", { body, token });
}

/** The top-up, which the server checks with its provider first. */
export function getTopup(token: string, id: number): Promise<Topup> {
  return request("GET", `/credits/topup/${id}`, { token });
}

/**
 * Has the wallet behind `uri`, a `nostr+walletconnect:` URI, pay the
 * top-up's invoice. The server uses it for this payment only.
 */
export function payWithNwc(
  token: string,
  id: number,
  uri: string,
): Promise<Topup> {
  const body = { uri };
  return request("POST", `/credits/topup/${id}/nwc`, { body, token });
}

/** Pays a fake top-up, in dev and on staging. */
export function fakePay(token: string, id: number): Promise<Topup> {
  return request("POST", `/credits/topup/${id}/fake-pay`, { token });
}
