import { afterEach, describe, expect, it, vi } from "vitest";
import type { CreditsView, PlanView } from "../../wasm/lexe_bot_wasm.js";
import { allowanceLine, freeTimeEnding, freeTimeLine, planBlock } from "./plan";

const now = Date.UTC(2026, 10, 14, 12);
/** Dec 4 and Jan 3, noon UTC, in unix seconds: the same day everywhere. */
const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
const JAN_3 = Date.UTC(2027, 0, 3, 12) / 1000;
const NOV_20 = Date.UTC(2026, 10, 20, 12) / 1000;

function credits(
  plan: PlanView | null,
  can: CreditsView["can"]["plan"],
  plan_by: CreditsView["can"]["plan_by"] = can === "manage" ? [] : ["card"],
): CreditsView {
  return {
    balance_micro: 0,
    balance: "0 credits",
    spendable: "5,000 credits",
    spendable_from: null,
    out_of_credit: false,
    why_out: null,
    why_out_message: null,
    plan,
    wallet: null,
    methods: { card: null, wallets: [], plan: null, top_up: null },
    connect: null,
    can: {
      plan: can,
      plan_by,
      top_up_by: plan?.state === "active" ? ["card"] : [],
      connect_wallet: false,
      add_card: false,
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
      search_price: null,
    },
    payment: null,
    portal: null,
    changing: null,
  };
}

function plan(change: Partial<PlanView>): PlanView {
  return {
    name: "lexe.bot",
    state: "active",
    paid_until: DEC_4,
    renews_by: "card",
    renewal: null,
    method: "card",
    allowance: null,
    comeback: null,
    standing: {
      kind: "active",
      until: DEC_4,
      renews: true,
      free: false,
      breaks_at: null,
    },
    ...change,
  };
}

const block = (c: CreditsView) => planBlock(c, now);
/** The plan to start, from an offer with no month free. */
const offer = {
  price: "$25",
  covers: "a month",
  after: "Cancel any time.",
  includes: [
    "Your own cloud computer, storage included",
    "5,000 credits to use each week",
  ],
};
/** An active plan's terms, from the offer. */
const terms = "$25 a month, with 5,000 credits each week.";

describe("planBlock", () => {
  const start = {
    label: "Start the plan",
    intent: { kind: "plan_checkout", method: "card" },
  };

  it("offers the plan to an account without one", () => {
    expect(block(credits(null, "start"))).toEqual({
      lines: [],
      offer,
      actions: [start],
    });
  });

  it("says when a broken plan ended, then offers it", () => {
    const broken = plan({ state: "broken", renews_by: null });
    expect(block(credits(broken, "start"))).toEqual({
      lines: ["The plan ended on Dec 4."],
      offer,
      actions: [start],
    });
  });

  it("says when an active plan renews, or is paid or free until", () => {
    const manage = {
      label: "Manage on Stripe",
      intent: { kind: "open_portal" },
    };
    expect(block(credits(plan({}), "manage"))).toEqual({
      lines: ["Renews on Dec 4", terms],
      offer: null,
      actions: [manage],
    });
    const cancelled = plan({ renews_by: null });
    expect(block(credits(cancelled, "manage"))).toEqual({
      lines: ["Paid until Dec 4", terms],
      offer: null,
      actions: [manage],
    });
    // A plan Lexe gave is free, not paid.
    const comped = plan({ renews_by: null, method: "comp" });
    expect(block(credits(comped, "add_card"))).toEqual({
      lines: ["Free until Dec 4", terms],
      offer: null,
      actions: [
        {
          label: "Add a card",
          intent: { kind: "plan_checkout", method: "card" },
          note: "The plan ends then unless a card is added.",
        },
      ],
    });
  });

  it("stops a plan's renewal, or resumes it", () => {
    const renews = plan({ renewal: "renews" });
    // Rarely wanted, it comes last.
    expect(block(credits(renews, "manage")).actions.at(-1)).toEqual({
      label: "Stop renewal",
      intent: { kind: "set_renewal", renews: false },
      confirm: "The plan runs until Dec 4, then ends.",
    });
    const ends = plan({ renewal: "ends", renews_by: null });
    expect(block(credits(ends, "manage"))).toEqual({
      lines: ["Ends on Dec 4", terms],
      offer: null,
      actions: [
        {
          label: "Resume renewal",
          intent: { kind: "set_renewal", renews: true },
        },
        { label: "Manage on Stripe", intent: { kind: "open_portal" } },
      ],
    });
  });

  it("says what coming back to a lapsed plan costs", () => {
    const comeback = { months: 2, price: "$50", paid_until: JAN_3 };
    const lapsed = plan({
      state: "lapsed",
      renews_by: null,
      paid_until: Date.UTC(2026, 9, 4, 12) / 1000,
      comeback: { ...comeback, breaks_at: NOV_20 },
    });
    expect(block(credits(lapsed, "come_back"))).toEqual({
      lines: [
        "The plan ended on Oct 4. Pay $50 to come back: that covers it " +
          "until Jan 3, 2027.",
        "Pay by Nov 20 to keep your computer and its files.",
      ],
      offer: null,
      actions: [
        {
          label: "Pay $50",
          intent: { kind: "plan_checkout", method: "card" },
        },
      ],
    });
  });

  it("says a first payment's months free with the price", () => {
    const offering = (free: number, c: CreditsView): CreditsView => ({
      ...c,
      offer: { ...c.offer, plan_free_months: free },
    });
    expect(block(offering(1, credits(null, "start"))).offer).toEqual({
      ...offer,
      covers: "for your first two months",
      after: "Then $25 a month. Cancel any time.",
    });
    expect(block(offering(2, credits(null, "start"))).offer).toMatchObject({
      covers: "for your first 3 months",
    });
    const two = " Your first two months for the price of one.";
    const comped = plan({ renews_by: null, method: "comp" });
    expect(block(offering(2, credits(comped, "add_card"))).lines).toEqual([
      "Free until Dec 4",
      `${terms} Your first 3 months for the price of one.`,
    ]);
    const lapsed = plan({
      state: "lapsed",
      renews_by: null,
      method: "comp",
      comeback: { months: 1, price: "$25", paid_until: JAN_3, breaks_at: 0 },
    });
    expect(block(offering(1, credits(lapsed, "come_back"))).lines[0]).toBe(
      "The plan ended on Dec 4. Pay $25 to come back: that covers it until " +
        `Jan 3, 2027.${two}`,
    );
  });

  it("asks for an update to read a plan it doesn't know", () => {
    const unknown = plan({ state: "unknown" });
    expect(block(credits(unknown, "start"))).toEqual({
      lines: ["Update lexe.bot to see the plan."],
      offer: null,
      actions: [],
    });
  });
});

describe("planBlock, with a wallet", () => {
  const card = { kind: "plan_checkout", method: "card" } as const;
  const wallet = { kind: "plan_checkout", method: "wallet" } as const;
  const both = ["card", "wallet"] as CreditsView["can"]["plan_by"];
  const labels = (c: CreditsView) => block(c).actions.map((a) => a.label);

  it("says the wallet renews the plan", () => {
    const renews = plan({ renews_by: "wallet", method: "wallet" });
    expect(block(credits(renews, "add_card")).lines).toEqual([
      "Renews on Dec 4 from your wallet",
      terms,
    ]);
  });

  it("starts the plan, or comes back, from the wallet", () => {
    expect(block(credits(null, "start", both)).actions).toEqual([
      { label: "Start the plan", intent: card },
      { label: "Start the plan from wallet", intent: wallet },
    ]);
    const comeback = { months: 2, price: "$50", paid_until: JAN_3 };
    const lapsed = plan({
      state: "lapsed",
      renews_by: null,
      comeback: { ...comeback, breaks_at: NOV_20 },
    });
    expect(labels(credits(lapsed, "come_back", both))).toEqual([
      "Pay $50",
      "Pay $50 from wallet",
    ]);
  });

  it("renews from the wallet, charging nothing now", () => {
    const comped = plan({ renews_by: null, method: "comp" });
    expect(block(credits(comped, "add_card", both)).actions).toEqual([
      {
        label: "Add a card",
        intent: card,
        note: "The plan ends then unless a card is added.",
      },
      {
        label: "Renew from wallet",
        intent: wallet,
        note:
          "Nothing is charged now. The wallet pays for each month from " +
          "Dec 4.",
      },
    ]);
  });

  it("resumes a wallet's stopped renewal by the renewal's control", () => {
    const stopped = plan({
      renewal: "ends",
      renews_by: null,
      method: "wallet",
    });
    expect(labels(credits(stopped, "add_card", both))).toEqual([
      "Resume renewal",
      "Add a card",
    ]);
  });

  it("renews by card instead of the wallet", () => {
    const renews = plan({ renews_by: "wallet", method: "wallet" });
    expect(block(credits(renews, "add_card")).actions).toEqual([
      { label: "Renew by card instead", intent: card },
    ]);
  });

  it("renews from the wallet instead of the card", () => {
    const actions = block(credits(plan({}), "manage", ["wallet"])).actions;
    expect(actions).toEqual([
      { label: "Manage on Stripe", intent: { kind: "open_portal" } },
      {
        label: "Renew from wallet instead",
        intent: wallet,
        note:
          "Nothing is charged now. The wallet pays for each month from " +
          "Dec 4, and the renewal on Stripe ends.",
      },
    ]);
  });
});

describe("the end of a plan Lexe gave", () => {
  /** Noon UTC on `day` of `month` (10 for November) of 2026, in unix ms. */
  const noon = (month: number, day: number) => Date.UTC(2026, month, day, 12);
  const comped = plan({ renews_by: null, method: "comp" });
  const ends = "Your free time ends Dec 4. Add a card to keep going.";

  it("says so in its last 7 days, and on the last that it is today", () => {
    expect(freeTimeEnding(comped, noon(10, 26))).toBeNull();
    expect(freeTimeEnding(comped, noon(10, 27))).toBe(ends);
    expect(freeTimeEnding(comped, noon(11, 3))).toBe(ends);
    expect(freeTimeEnding(comped, noon(11, 4))).toBe(
      "Your free time ends today. Add a card to keep going.",
    );
    // The plan is over.
    expect(freeTimeEnding(comped, noon(11, 5))).toBeNull();

    // Counted across a month and a year, dated as `day` dates it.
    const jan3 = plan({ ...comped, paid_until: JAN_3 });
    expect(freeTimeEnding(jan3, noon(11, 26))).toBeNull();
    expect(freeTimeEnding(jan3, noon(11, 27))).toBe(
      "Your free time ends Jan 3, 2027. Add a card to keep going.",
    );
  });

  it("says nothing of a plan something pays for", () => {
    const at = noon(11, 3);
    const paid = plan({ renews_by: null });
    expect(freeTimeEnding(paid, at)).toBeNull();
    const renews = plan({ method: "comp", renewal: "renews" });
    expect(freeTimeEnding(renews, at)).toBeNull();
    // A card that stopped renewing it can resume it.
    const stopped = plan({ ...comped, renewal: "ends" });
    expect(freeTimeEnding(stopped, at)).toBeNull();
  });

  it("says it by a new chat's greeting in place of saying it is free", () => {
    expect(freeTimeLine(comped, 0, noon(10, 26))).toBe(
      "lexe.bot is free for you until Dec 4.",
    );
    expect(freeTimeLine(comped, 0, noon(11, 3))).toBe(ends);
    expect(freeTimeLine(comped, 1, noon(11, 3))).toBeNull();
  });
});

describe("allowanceLine", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("says its reset as the browser's language joins a day and a time", () => {
    vi.stubGlobal("navigator", { language: "vi" });
    const resets_at = new Date(2026, 10, 20, 17).getTime() / 1000;
    const allowance = {
      size: "5,000",
      left: "3,000",
      percent_used: 40,
      used_up: false,
      over: null,
      resets_at,
    };
    const now = new Date(2026, 10, 14).getTime();
    expect(allowanceLine(allowance, now)).toBe(
      "3,000 of 5,000 credits left · resets 17:00 20 thg 11",
    );
  });
});
