import { describe, expect, it } from "vitest";
import type {
  CreditsView,
  OfferView,
  PlanState,
} from "../../wasm/lexe_bot_wasm.js";
import {
  allowed,
  centsOf,
  payLabel,
  planFirst,
  startingDollars,
} from "./topUp";

const offer: OfferView = {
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
  search_price: null,
};

describe("a top-up's amount", () => {
  it("reads dollars as typed, to the cent", () => {
    expect(centsOf("25")).toBe(2500);
    expect(centsOf(" 25.5 ")).toBe(2550);
    expect(centsOf("19.99")).toBe(1999);
    for (const typed of ["", "abc", "-5", "1.234", "1e3", "$25"]) {
      expect(centsOf(typed)).toBeNull();
    }
  });

  it("starts at the offer's suggestion", () => {
    expect(startingDollars(offer)).toBe("25");
  });

  it("allows only the offer's range", () => {
    expect(allowed(999, offer)).toBe(false);
    expect(allowed(1000, offer)).toBe(true);
    expect(allowed(100000, offer)).toBe(true);
    expect(allowed(100001, offer)).toBe(false);
    expect(allowed(null, offer)).toBe(false);
  });
});

describe("payLabel", () => {
  it("names each way to pay for a top-up", () => {
    expect(payLabel("card", "$25")).toBe("Pay $25");
    expect(payLabel("card", null)).toBe("Pay");
    expect(payLabel("wallet", "$25")).toBe("Pay from wallet");
    expect(payLabel("invoice", "$25")).toBe("Pay a Lightning invoice");
    expect(payLabel("comp", "$25")).toBeNull();
  });
});

describe("planFirst", () => {
  /** An account whose plan is in `state`, if it has one. */
  const account = (state: PlanState | null, balance_micro = 0) =>
    ({ plan: state && { state }, balance_micro }) as CreditsView;

  it("leads to the plan to start, or to restart once it lapsed", () => {
    const rest = "to get credits.";
    const start = { link: "Start a plan", rest };
    expect(planFirst(account(null))).toEqual(start);
    expect(planFirst(account("broken"))).toEqual(start);
    expect(planFirst(account("lapsed"))).toEqual({
      link: "Restart your plan",
      rest,
    });
  });

  it("says credits left over can be used again", () => {
    expect(planFirst(account(null, 1))?.rest).toBe("to use your credits.");
    expect(planFirst(account(null, -1))?.rest).toBe("to get credits.");
  });

  it("has no plan to start while one is active, or can't be read", () => {
    expect(planFirst(account("active"))).toBeNull();
    expect(planFirst(account("unknown"))).toBeNull();
  });
});
