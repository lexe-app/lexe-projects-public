import { describe, expect, it } from "vitest";
import type { OfferView, PlanView } from "../../wasm/lexe_bot_wasm.js";
import {
  activePlan,
  creditsView,
  duePlan,
  freeView,
  planView,
} from "../test/credits";
import {
  allowed,
  centsOf,
  extraAbout,
  extraActive,
  lacking,
  showsExtra,
  startingDollars,
} from "./topUp";

const offer: OfferView = {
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
  search_price: null,
  apple: null,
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

describe("extra credits", () => {
  const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
  const view = (plan: PlanView | null, balance_micro = 0) =>
    creditsView(plan ? null : "no_plan", { plan, balance_micro });
  const comeback = { months: 1, price: "$25", paid_until: 0, breaks_at: 0 };
  const ended = planView({ kind: "ended", on: DEC_4, free: false, comeback });

  it("may be bought while the plan is active, or due within its grace", () => {
    expect(extraActive(view(activePlan(DEC_4)))).toBe(true);
    expect(extraActive(view(duePlan(DEC_4)))).toBe(true);
    expect(extraActive(view(duePlan(DEC_4, { paused: true })))).toBe(false);
    expect(extraActive(view(ended))).toBe(false);
    expect(extraActive(view(null))).toBe(false);
  });

  it("show while they may be bought, or some are left", () => {
    expect(showsExtra(view(activePlan(DEC_4)))).toBe(true);
    expect(showsExtra(view(null))).toBe(false);
    expect(showsExtra(view(null, 1))).toBe(true);
  });

  it("show on the free tier while the core says what they pay for", () => {
    const free = (balance_micro: number, balance: string | null) =>
      creditsView(null, { balance_micro, free: freeView("Free", { balance }) });
    expect(showsExtra(free(600, null))).toBe(false);
    const runs = "Your cloud computer runs on them.";
    expect(showsExtra(free(1000, runs))).toBe(true);
    expect(extraAbout(free(1000, runs))).toBe(runs);
  });

  it("say what they are, or that they're kept", () => {
    expect(extraAbout(view(activePlan(DEC_4)))).toBe(
      "Extra credits are used once this week's credits run out, and never " +
        "expire.",
    );
    expect(extraAbout(view(duePlan(DEC_4, { paused: true })))).toBe(
      "Extra credits are kept, and work again once the plan is paid.",
    );
    for (const plan of [ended, null]) {
      expect(extraAbout(view(plan, 1))).toBe(
        "Extra credits are kept, and work again with a plan.",
      );
    }
  });

  it("are lacking while out of credit with none left", () => {
    expect(lacking(creditsView("used_up", { balance_micro: 0 }))).toBe(true);
    expect(lacking(creditsView("no_plan"))).toBe(false);
    expect(lacking(creditsView(null, { balance_micro: 0 }))).toBe(false);
  });
});
