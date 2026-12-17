/** An account's credit, built by hand for a test. */

import type { CreditsView, WhyOut } from "../../wasm/lexe_bot_wasm.js";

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
    balance_micro: 12_345_678,
    balance: "12,345 credits",
    spendable: why_out ? "0 credits" : "17,345 credits",
    spendable_from: null,
    out_of_credit: why_out !== null,
    why_out,
    why_out_message: why_out && `Out: ${why_out}.`,
    plan: null,
    wallet: null,
    methods: { card: null, wallets: [], plan: null, top_up: null },
    connect: null,
    can: {
      plan: why_out === "lapsed" ? "come_back" : "start",
      plan_by: ["card"],
      top_up_by: [],
      connect_wallet: false,
      add_card: true,
      invoice: false,
    },
    offer: {
      plan_price: "$25",
      allowance: "5,000 credits",
      weekly: "5,000 subscription credits",
      top_up_min_cents: 1000,
      top_up_min: "$10",
      top_up_default_cents: 2500,
      top_up_default: "$25",
      top_up_max_cents: 100000,
      top_up_max: "$1,000",
      lexe_read_only: false,
      plan_free_months: 0,
      search_price: "75 credits",
    },
    payment: null,
    portal: null,
    changing: null,
    ...change,
  };
}
