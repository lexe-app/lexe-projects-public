// @vitest-environment happy-dom
import { createRawSnippet } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AllowanceView,
  CreditsSummary,
  CreditsView,
} from "../../wasm/lexe_bot_wasm.js";
import {
  activePlan,
  creditSummary,
  creditsView,
  weeklyFigure,
} from "../test/credits";
import { render } from "../test/mount.svelte";
import { forgetPlaces } from "./places.svelte";
import SimpleCredits from "./SimpleCredits.svelte";

vi.mock("../lib/views.svelte", () => ({
  dispatch: () => {},
  views: { homes: [], models: [] },
  onAccountGone: () => () => {},
}));
vi.mock("../lib/client", () => ({
  dollarWords: (cents: number) => `$${cents / 100}`,
  topUpCreditWords: (cents: number) => `${cents * 10} credits`,
  qrCode: () => ({ size: 1, dark: [true] }),
  endWallet: null,
}));

const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
const ALLOWANCE: AllowanceView = {
  size: "5,000",
  left: "3,000",
  percent_used: 40,
  used_up: false,
  over: null,
  resets_at: DEC_4,
};

function page(
  summary: Partial<CreditsSummary>,
  allowance: AllowanceView | null = ALLOWANCE,
  change: Partial<CreditsView> = {},
) {
  const { target } = render(SimpleCredits, {
    activity: createRawSnippet(() => ({ render: () => "<p>None</p>" })),
    credits: {
      ...creditsView(null, { plan: { ...activePlan(DEC_4), allowance } }),
      summary: creditSummary({
        plan: { kind: "ends", at: DEC_4, files_at: null },
        ...summary,
      }),
      ...change,
    },
  });
  return target;
}

/** The page's top: the plan, the balance and each panel's words. */
function top(...args: Parameters<typeof page>) {
  const target = page(...args);
  const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();
  return [...target.querySelectorAll(".top, .overview, .part")].map(words);
}

describe("the top of Credits", () => {
  // In the plan's year, so that its dates name none.
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"], now: Date.UTC(2026, 10, 14, 12) });
    forgetPlaces();
  });
  afterEach(() => vi.useRealTimers());

  it("promises no refill to a plan that ends before it", () => {
    expect(top({ left: 15_345 })).toEqual([
      "Plan Active $25 a month Ends on Dec 4.",
      "15,345 credits left",
      "Weekly credits 3,000 of 5,000 left",
      "Extra credits 12,345 Used after weekly credits. " +
        "They carry over from week to week.",
    ]);
  });

  it("leads the week's figure with all of them in a full week", () => {
    const full = { ...ALLOWANCE, left: "5,000", percent_used: 0 };
    const target = page({ left: 17_345 }, full);
    expect(weeklyFigure(target)).toEqual({
      left: "5,000",
      total: "of 5,000 left",
      heard: "5,000 of 5,000 left",
    });
    const bar = target.querySelector("[role=progressbar]");
    expect(bar?.getAttribute("aria-valuenow")).toBe("100");
  });

  it("shows no extra credits with none left and none to buy", () => {
    expect(top({ left: 3_000, saved: 0 })).toEqual([
      "Plan Active $25 a month Ends on Dec 4.",
      "3,000 credits left",
      "Weekly credits 3,000 of 5,000 left",
    ]);
  });

  it("says what is owed while weekly credits still cover it", () => {
    const [, lead, weekly] = top({ left: 2_000, saved: 0, owed: 1_000 });
    expect(lead).toBe("2,000 credits left You owe 1,000 credits.");
    expect(weekly).toContain("3,000 of 5,000 left");
  });

  it("keeps a purchase under way once no other may start", () => {
    const payment: CreditsView["payment"] = {
      purpose: "top_up",
      method: "invoice",
      price: "$40",
      months: null,
      buys: "40,000 credits",
      sats: null,
      state: { kind: "expired" },
      wallet: null,
    };
    const parts = top({ saved: 0 }, ALLOWANCE, { payment });
    expect(parts[3]).toMatch(/^Extra credits 0 .*This invoice expired unpaid/);
  });

  it("says each thing once where the free tier's trial waits", () => {
    const [, lead] = top(
      {
        left: 0,
        owed: 420,
        saved: 0,
        plan: { kind: "free" },
        standing: { kind: "out", why: "below_zero" },
        trial_waiting: 2_500,
      },
      null,
      { plan: null },
    );
    expect(lead).toBe(
      "Out of credits You owe 420 credits. " +
        "Your trial's 2,500 credits will arrive on a later day.",
    );
  });
});
