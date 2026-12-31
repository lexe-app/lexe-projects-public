/** An account's credit, built by hand for a test. */

import type {
  CreditsSummary,
  CreditsView,
  DueView,
  FreeView,
  PlanStanding,
  PlanView,
  WalletView,
  WhyOut,
} from "../../wasm/lexe_bot_wasm.js";

/**
 * An account's credit, out of it for `why_out` unless null, else with
 * 17,345 credits to spend, with no plan and the offer's $25 plan, as
 * `change` doesn't say otherwise. The core's sentence for `why_out` stands
 * in as `Out: <why_out>.`
 */
export function creditsView(
  why_out: WhyOut | null,
  change: Partial<CreditsView> = {},
): CreditsView {
  return {
    summary: creditSummary(
      why_out
        ? {
            left: 0,
            standing: { kind: "out", why: why_out },
            action: "see_plan",
          }
        : {},
    ),
    balance_micro: 12_345_678,
    balance: "12,345 credits",
    spendable: why_out ? "0 credits" : "17,345 credits",
    spendable_from: null,
    worth:
      "1,000 credits are worth $1. Credits pay for your agent's models and " +
      "web searches, and for the time Cloud's computer is awake and the " +
      "data that it sends.",
    out_of_credit: why_out !== null,
    why_out,
    why_out_message: why_out && `Out: ${why_out}.`,
    free: null,
    plan: null,
    methods: { card: null, wallets: [], plan: null, top_up: null },
    connect: null,
    can: {
      connect_wallet: false,
      add_card: true,
      invoice: false,
    },
    offer: {
      plan_price: "$25",
      allowance: "5,000 credits",
      weekly: "5,000 weekly credits",
      top_up_min_cents: 1000,
      top_up_min: "$10",
      top_up_default_cents: 2500,
      top_up_default: "$25",
      top_up_max_cents: 100000,
      top_up_max: "$1,000",
      lexe_read_only: false,
      plan_free_months: 0,
      search_price: "75 credits",
      apple: null,
    },
    payment: null,
    portal: null,
    changing: null,
    ...change,
  };
}

/** The free tier's day, as its `line` reads, but as `change` says. */
export function freeView(
  line: string,
  change: Partial<FreeView> = {},
): FreeView {
  return {
    line,
    lead: null,
    low: null,
    offers_plan: false,
    balance: null,
    computer_spent: null,
    trial: null,
    routines: "Routines wait.",
    routine_wait: "Waits for Cloud.",
    ...change,
  };
}

/** A plan that stands as `standing`. */
export function planView(standing: PlanStanding): PlanView {
  return { name: "lexe.bot", allowance: null, standing, apple: null };
}

/** A plan paid for until `until`, which renews, but as `change` says. */
export function activePlan(
  until: number,
  change: Partial<Extract<PlanStanding, { kind: "active" }>> = {},
): PlanView {
  return planView({
    kind: "active",
    until,
    renews: true,
    free: false,
    breaks_at: null,
    ...change,
  });
}

/** A plan due since `since`, a month of $25, within its grace, failed by `failure`. */
export function duePlan(
  since: number,
  change: Partial<DueView> = {},
): PlanView {
  const day = 86_400;
  return planView({
    kind: "due",
    due: {
      since,
      grace_until: since + day,
      paused: false,
      months: 1,
      price: "$25",
      paid_until: since + 30 * day,
      breaks_at: since + 45 * day,
      failure: null,
      ...change,
    },
  });
}

/** Wallet `id`, a ready Alby Hub connected Nov 2, 2026, but as `change` says. */
export function walletView(
  id: number,
  change: Partial<WalletView> = {},
): WalletView {
  return {
    id,
    kind: "nwc",
    name: "Alby Hub",
    connected_at: Date.UTC(2026, 10, 2, 12) / 1000,
    expires_at: null,
    standing: { kind: "ready" },
    pays: true,
    ...change,
  };
}

/** The Visa that the account's methods name. */
export const VISA = { name: "Visa ending in 4242" };

export function creditSummary(
  change: Partial<CreditsSummary> = {},
): CreditsSummary {
  return {
    left: 17_345,
    standing: { kind: "normal" },
    refill: null,
    action: "none",
    plan: { kind: "no_plan" },
    plan_price: { kind: "usd", amount: "$25" },
    plan_weekly_credits: 5_000,
    weekly_left: 5_000,
    saved: 12_345,
    owed: 0,
    daily_credits: null,
    trial_waiting: null,
    computer_spent: false,
    ...change,
  };
}
