import { describe, expect, it } from "vitest";
import type {
  AppleRenewal,
  CreditsView,
  HomeView,
  MethodsView,
  PlanFailureView,
  PlanView,
} from "../../wasm/lexe_bot_wasm.js";
import {
  activePlan,
  creditSummary,
  creditsView,
  duePlan,
  freeView,
  planView,
  VISA,
  walletView,
} from "../test/credits";
import {
  appleRenews,
  appleRetryCard,
  dueCard,
  endedWords,
  extraLine,
  freeTimeLine,
  headline,
  lastPlanLine,
  managesAtApple,
  methodHint,
  planKind,
  planOffer,
  renewalLine,
  restartHint,
  retryWhen,
  termsLine,
  weeklyLine,
} from "./plan";

const now = Date.UTC(2026, 10, 14, 12);
/** Noon UTC, in unix seconds: the same day everywhere. */
const noon = (month: number, day: number, year = 2026) =>
  Date.UTC(year, month, day, 12) / 1000;
const DEC_4 = noon(11, 4);
const JAN_3 = noon(0, 3, 2027);
const NOV_14 = noon(10, 14);
/** A time of day, kept on one line, as the user's zone says it. */
const TIME = /\d{1,2}:\d\d [AP]M/.source;
/** `words`, its spaces as the panel keeps a date on one line. */
const kept = (words: string) => words.replaceAll(" ", " ");

/** Alby Hub picked for both, and the Visa, as `change` says. */
function methods(change: Partial<MethodsView> = {}): MethodsView {
  return {
    card: VISA,
    wallets: [walletView(1)],
    plan: { kind: "wallet", id: 1 },
    top_up: { kind: "wallet", id: 1 },
    ...change,
  };
}

/** The account with `plan`, paid by `methods`, and as `change` says. */
function credits(
  plan: PlanView | null,
  change: Partial<CreditsView> = {},
): CreditsView {
  return creditsView(null, { plan, methods: methods(), ...change });
}

const failure = (change: Partial<PlanFailureView> = {}): PlanFailureView => ({
  at: NOV_14,
  wallet: "Alby Hub",
  price: "$25",
  why: "Not enough funds in your wallet.",
  next_attempt_at: NOV_14 + 2 * 3600,
  ...change,
});

describe("the Plan panel's view", () => {
  it("offers the plan without one, or once it broke", () => {
    expect(planKind(credits(null))).toBe("none");
    expect(planKind(credits(planView({ kind: "broken", on: DEC_4 })))).toBe(
      "none",
    );
    expect(planKind(credits(activePlan(DEC_4)))).toBe("subscribed");
    expect(planKind(credits(duePlan(NOV_14)))).toBe("subscribed");
    const comeback = { months: 1, price: "$25", paid_until: 0, breaks_at: 0 };
    const ended = planView({ kind: "ended", on: DEC_4, free: false, comeback });
    expect(planKind(credits(ended))).toBe("ended");
    expect(planKind(credits(planView({ kind: "unknown" })))).toBe("unknown");
  });
});

describe("the plan on offer", () => {
  const includes = [
    "Your own cloud computer, storage included",
    "5,000 credits each week. We use these credits before your " +
      "extra credits. Unused weekly credits don't roll over.",
  ];

  it("costs a month", () => {
    expect(planOffer(credits(null).offer)).toEqual({
      price: "$25",
      covers: "a month",
      after: "Cancel any time.",
      includes,
    });
  });

  it("says a first payment's months free with the price", () => {
    const offer = { ...credits(null).offer, plan_free_months: 1 };
    expect(planOffer(offer)).toEqual({
      price: "$25",
      covers: "for your first two months",
      after: "Then $25 a month. Cancel any time.",
      includes,
    });
    expect(planOffer({ ...offer, plan_free_months: 2 }).covers).toBe(
      "for your first 3 months",
    );
  });

  it("says when the last plan ended, and its computer's deletion", () => {
    const broken = credits(planView({ kind: "broken", on: noon(9, 1) }));
    const cloud = (state: HomeView["state"]) =>
      ({ id: "c", kind: "cloud", name: "Cloud", state }) as HomeView;
    const gone = cloud({
      kind: "no_computer",
      deleted_at: noon(10, 10),
      next: "with_plan",
    });
    expect(lastPlanLine(broken, [gone], { now })).toBe(
      `Your last plan ended on ${kept("Oct 1")}, and Cloud's computer was ` +
        `deleted on ${kept("Nov 10")}. Your chats are kept.`,
    );
    // Not deleted yet, or under the new chat's page's own words.
    const asleep = cloud({ kind: "asleep" });
    expect(lastPlanLine(broken, [asleep], { now })).toBe(
      `Your last plan ended on ${kept("Oct 1")}.`,
    );
    expect(lastPlanLine(broken, [gone], { full: false, now })).toBe(
      `Your last plan ended on ${kept("Oct 1")}.`,
    );
    expect(lastPlanLine(credits(null), [gone], { now })).toBeNull();
  });
});

describe("an ended plan", () => {
  const comeback = {
    months: 1,
    price: "$25",
    paid_until: noon(11, 14),
    breaks_at: noon(11, 20),
  };

  it("says it ended as renewal was off, and when its computer goes", () => {
    const on = noon(10, 4);
    expect(endedWords({ on, free: false, comeback }, now)).toEqual({
      headline: `Your plan ended on ${kept("Nov 4")}`,
      why: "You turned off renewal.",
      deleted:
        `Cloud's computer and files will be deleted on or after ` +
        `${kept("Dec 20")}, which can't be undone. Your chats won't be ` +
        "deleted.",
    });
  });

  it("says a free plan ran out, not that renewal was off", () => {
    const on = noon(10, 4);
    expect(endedWords({ on, free: true, comeback }, now)).toMatchObject({
      headline: `Your free plan ended on ${kept("Nov 4")}`,
      why: null,
    });
  });

  it("says what restarting it pays for: a month from today", () => {
    const { offer } = credits(null);
    expect(restartHint(comeback, offer, now)).toBe(
      `$25 pays for the plan from today until ${kept("Dec 14")}.`,
    );
    expect(restartHint({ ...comeback, price: "$30" }, offer, now)).toBe(
      `$30 pays for the plan from today until ${kept("Dec 14")}.`,
    );
    const free = { ...offer, plan_free_months: 1 };
    expect(restartHint(comeback, free, now)).toBe(
      `$25 pays for the plan from today until ${kept("Dec 14")}. You get ` +
        "your first two months for the price of one.",
    );
  });
});

describe("where a plan stands", () => {
  it("renews by what can pay it, or ends", () => {
    expect(headline(credits(activePlan(DEC_4)), now)).toBe(
      `Renews on ${kept("Dec 4")}`,
    );
    const off = credits(activePlan(DEC_4, { renews: false }));
    expect(headline(off, now)).toBe(`Ends on ${kept("Dec 4")}`);
  });

  it("is paid, or free, until its end, with nothing to renew it", () => {
    const none = methods({ plan: null });
    expect(headline(credits(activePlan(DEC_4), { methods: none }), now)).toBe(
      `Paid until ${kept("Dec 4")}`,
    );
    const revoked = methods({
      wallets: [walletView(1, { pays: false })],
    });
    expect(
      headline(credits(activePlan(DEC_4), { methods: revoked }), now),
    ).toBe(`Paid until ${kept("Dec 4")}`);
    const free = activePlan(DEC_4, { free: true, renews: false });
    expect(headline(credits(free, { methods: none }), now)).toBe(
      `Free until ${kept("Dec 4")}`,
    );
  });

  it("is due since its months ended, or paused since its grace", () => {
    const failed = duePlan(NOV_14, { failure: failure() });
    expect(headline(credits(failed), now)).toBe(
      `Payment due since ${kept("Nov 14")}`,
    );
    const paused = duePlan(noon(10, 11), { paused: true, failure: failure() });
    expect(headline(credits(paused), now)).toBe(
      `Paused since ${kept("Nov 12")}`,
    );
  });

  it("still renews while its first payment is under way", () => {
    expect(headline(credits(duePlan(NOV_14)), now)).toBe(
      `Renews on ${kept("Nov 14")}`,
    );
  });

  it("uses the summary for renewal and payment-method prices", () => {
    const view = credits(activePlan(DEC_4), {
      summary: creditSummary({ plan_price: { kind: "usd", amount: "$32" } }),
    });
    const until = kept("Dec 4");
    expect(renewalLine(view, now)).toBe(`Alby Hub pays $32 on ${until}.`);
    expect(methodHint(view, now)).toBe(
      `Nothing is charged now. The payment method you pick pays $32 on ${until}.`,
    );
    const withoutPrice = {
      ...view,
      summary: creditSummary({ plan_price: null }),
    };
    expect(renewalLine(withoutPrice, now)).toBe(`Alby Hub pays on ${until}.`);
    expect(methodHint(withoutPrice, now)).toBe(
      `Nothing is charged now. The payment method you pick pays on ${until}.`,
    );
  });

  it("says its terms, and a first payment's months free", () => {
    const view = credits(activePlan(DEC_4));
    expect(termsLine(view)).toBe(
      "The plan is $25 a month, and includes 5,000 weekly credits.",
    );
    expect(
      termsLine({ ...view, offer: { ...view.offer, plan_free_months: 1 } }),
    ).toBe(
      "The plan is $25 a month, and includes 5,000 weekly credits. You get " +
        "your first two months for the price of one.",
    );
  });
});

describe("a plan that is due", () => {
  it("says what failed, why, and when it's tried again", () => {
    const due = duePlan(NOV_14, { failure: failure() }).standing;
    if (due.kind !== "due") throw new Error("Due");
    const card = dueCard(due.due, false, now);
    expect(card).toMatchObject({
      tone: "warn",
      heading: "Your $25 payment from Alby Hub didn't go through.",
      after: expect.stringMatching(
        new RegExp(`^Everything stays working until Nov 15, ${TIME}\\.$`),
      ),
    });
    expect(card?.said).toEqual([
      "Reason: Not enough funds in your wallet.",
      expect.stringMatching(
        new RegExp(`^We'll try again today at ${TIME}\\.$`),
      ),
    ]);
  });

  it("says a card's failure, with no reason, and no next try", () => {
    const silent = failure({ wallet: null, why: null, next_attempt_at: null });
    const due = duePlan(NOV_14, { failure: silent }).standing;
    if (due.kind !== "due") throw new Error("Due");
    expect(dueCard(due.due, false, now)).toMatchObject({
      heading: "Your $25 card payment didn't go through.",
      said: ["We've stopped trying by ourselves."],
    });
  });

  it("says a retry failed just now, and what more than a month cost", () => {
    const owed = failure({ price: "$50" });
    const due = duePlan(NOV_14, { failure: owed, price: "$50" }).standing;
    if (due.kind !== "due") throw new Error("Due");
    const card = dueCard(due.due, true, now);
    expect(card?.heading).toBe(
      "Your $50 payment from Alby Hub didn't go through.",
    );
    expect(card?.said.at(-1)).toBe("We tried just now.");
  });

  it("says nothing while its first payment is under way", () => {
    const due = duePlan(NOV_14).standing;
    if (due.kind !== "due") throw new Error("Due");
    expect(dueCard(due.due, false, now)).toBeNull();
  });

  it("says when a paused plan's computer goes, failed or not", () => {
    const since = noon(10, 11);
    const paused = duePlan(since, { paused: true }).standing;
    if (paused.kind !== "due") throw new Error("Due");
    expect(dueCard(paused.due, false, now)).toEqual({
      tone: "bad",
      heading: "Your $25 payment hasn't gone through.",
      said: [],
      after:
        "Your agent can't run until the plan is paid. Pay by " +
        `${kept("Dec 26")}, or Cloud's computer and files will be deleted, ` +
        "which can't be undone. Your chats won't be deleted.",
    });
  });

  it("tries again today, tomorrow, or on a later day", () => {
    const at = (day: number, hour: number) =>
      new Date(2026, 10, day, hour).getTime() / 1000;
    const local = new Date(2026, 10, 14, 9).getTime();
    expect(retryWhen(at(14, 15), local)).toMatch(
      new RegExp(`^today at ${TIME}$`),
    );
    expect(retryWhen(at(15, 9), local)).toMatch(
      new RegExp(`^tomorrow at ${TIME}$`),
    );
    expect(retryWhen(at(17, 9), local)).toMatch(
      new RegExp(`^on Nov 17 at ${TIME}$`),
    );
  });
});

describe("the plan's payment method", () => {
  it("pays what is due now, if anything is", () => {
    const due = credits(duePlan(NOV_14, { failure: failure() }));
    expect(methodHint(due, now)).toBe(
      "The payment method you pick pays what is due now, and the months " +
        "after.",
    );
  });

  it("charges nothing now, and pays at the plan's end", () => {
    expect(methodHint(credits(activePlan(DEC_4)), now)).toBe(
      "Nothing is charged now. The payment method you pick pays $25 on " +
        `${kept("Dec 4")}.`,
    );
  });

  it("leaves renewal off, once a method was picked, able to pay or not", () => {
    const off = activePlan(DEC_4, { renews: false });
    const says = "Nothing is charged now, and renewal stays off.";
    expect(methodHint(credits(off), now)).toBe(says);
    const revoked = methods({ wallets: [walletView(1, { pays: false })] });
    expect(methodHint(credits(off, { methods: revoked }), now)).toBe(says);
    // The first one picked turns it on.
    const none = methods({ plan: null });
    expect(methodHint(credits(off, { methods: none }), now)).toMatch(
      /^Nothing is charged now\. The payment method you pick pays/,
    );
  });

  it("turns a free plan's renewal on, whatever was picked", () => {
    const free = activePlan(DEC_4, { renews: false, free: true });
    expect(methodHint(credits(free), now)).toBe(
      "Nothing is charged now. The payment method you pick pays $25 on " +
        `${kept("Dec 4")}.`,
    );
  });
});

describe("the plan's renewal", () => {
  it("says what pays, and when", () => {
    expect(renewalLine(credits(activePlan(DEC_4)), now)).toBe(
      `Alby Hub pays $25 on ${kept("Dec 4")}.`,
    );
  });

  it("asks for a method while none can pay", () => {
    const none = methods({ plan: null });
    expect(
      renewalLine(credits(activePlan(DEC_4), { methods: none }), now),
    ).toBe(`Choose a payment method to keep the plan after ${kept("Dec 4")}.`);
  });

  it("says when the plan ends, and its computer goes, while off", () => {
    const off = activePlan(DEC_4, {
      renews: false,
      breaks_at: noon(0, 18, 2027),
    });
    expect(renewalLine(credits(off), now)).toBe(
      `The plan ends on ${kept("Dec 4")}. Cloud's computer and files are ` +
        `kept until ${kept("Jan 18, 2027")}. Your chats won't be deleted.`,
    );
    // An older server doesn't say when the computer goes.
    const unsaid = activePlan(DEC_4, { renews: false });
    expect(renewalLine(credits(unsaid), now)).toBe(
      `The plan ends on ${kept("Dec 4")}. Your chats won't be deleted.`,
    );
  });

  it("says who is paying what is due, until a try fails", () => {
    const paying = credits(duePlan(NOV_14, { price: "$50", months: 2 }));
    expect(renewalLine(paying, now)).toBe("Alby Hub is paying $50.");
    const failed = credits(duePlan(NOV_14, { failure: failure() }));
    expect(renewalLine(failed, now)).toBeNull();
    const paused = credits(duePlan(NOV_14, { paused: true }));
    expect(renewalLine(paused, now)).toBeNull();
  });
});

describe("a plan bought through Apple", () => {
  /**
   * The plan paid until Dec 4, whose subscription at Apple stands as
   * `apple`, and which Alby Hub renews after if `after`. While Apple renews
   * it, the core says that it renews, with nothing picked here to pay.
   */
  const byApple = (apple: AppleRenewal, after = false) =>
    credits(
      { ...activePlan(DEC_4, { renews: after || apple !== "ends" }), apple },
      { methods: methods({ plan: after ? { kind: "wallet", id: 1 } : null }) },
    );

  it("renews through the App Store, where it is managed", () => {
    for (const apple of ["renews", "unknown"] as const) {
      const renewing = byApple(apple);
      expect(headline(renewing, now)).toBe(`Renews on ${kept("Dec 4")}`);
      expect(renewalLine(renewing, now)).toBe("Renews through the App Store.");
      expect(appleRenews(renewing)).toBe(true);
      expect(managesAtApple(renewing)).toBe(true);
    }
  });

  it("with its renewal off at Apple, ends, or what renews it after does", () => {
    const ends = byApple("ends");
    expect(headline(ends, now)).toBe(`Ends on ${kept("Dec 4")}`);
    expect(renewalLine(ends, now)).toBe(
      "Turn renewal back on in your App Store subscriptions.",
    );
    expect(appleRenews(ends)).toBe(false);
    expect(managesAtApple(ends)).toBe(true);

    const after = byApple("ends", true);
    expect(headline(after, now)).toBe(`Renews on ${kept("Dec 4")}`);
    expect(renewalLine(after, now)).toBe(
      `Paid through Apple until ${kept("Dec 4")}. After that Alby Hub ` +
        "renews it.",
    );
    expect(managesAtApple(after)).toBe(false);
  });

  it("is paused while Apple retries its charge, with a card that says so", () => {
    const retrying = credits(
      {
        ...planView({ kind: "retrying", since: NOV_14, breaks_at: DEC_4 }),
        apple: "retrying",
      },
      { methods: methods({ plan: null }) },
    );
    expect(planKind(retrying)).toBe("subscribed");
    expect(headline(retrying, now)).toBe(`Paused since ${kept("Nov 14")}`);
    expect(appleRetryCard(retrying, now)).toEqual({
      tone: "bad",
      heading: "The App Store couldn't renew your plan.",
      said: [
        "It is trying again. Check the payment method in your Apple account.",
      ],
      after:
        "Your agent can't run until the plan is renewed. If it isn't " +
        `renewed by ${kept("Dec 4")}, Cloud's computer and files will be ` +
        "deleted, which can't be undone. Your chats won't be deleted.",
    });
    expect(appleRenews(retrying)).toBe(true);
    expect(managesAtApple(retrying)).toBe(false);
  });

  it("has no card unless Apple retries its charge", () => {
    expect(appleRetryCard(byApple("renews"), now)).toBeNull();
    expect(appleRetryCard(credits(activePlan(DEC_4)), now)).toBeNull();
  });
});

describe("the end of a free plan", () => {
  const at = (month: number, day: number) => Date.UTC(2026, month, day, 12);
  const comped = (until: number) =>
    credits(activePlan(until, { free: true }), {
      summary: creditSummary({
        plan: { kind: "complimentary", until, files_at: null },
      }),
    });
  const ends =
    "Your free plan ends Dec 4. Add a payment method to keep the plan.";

  it("warns in its last week, including a change of year", () => {
    expect(freeTimeLine(comped(DEC_4), 0, at(10, 26))).toBe(
      "lexe.bot is free for you until Dec 4.",
    );
    expect(freeTimeLine(comped(DEC_4), 0, at(10, 27))).toBe(ends);
    expect(freeTimeLine(comped(DEC_4), 0, at(11, 3))).toBe(ends);
    expect(freeTimeLine(comped(DEC_4), 0, at(11, 4))).toBe(
      "Your free plan ends today. Add a payment method to keep the plan.",
    );
    expect(freeTimeLine(comped(DEC_4), 0, at(11, 5))).toBeNull();
    expect(freeTimeLine(comped(JAN_3), 0, at(11, 27))).toBe(
      "Your free plan ends Jan 3, 2027. Add a payment method to keep the plan.",
    );
  });

  it("only shows by a new chat's greeting", () => {
    expect(freeTimeLine(comped(DEC_4), 1, at(11, 3))).toBeNull();
    expect(freeTimeLine(credits(activePlan(DEC_4)), 0, at(10, 26))).toBeNull();
    expect(freeTimeLine(null, 0, at(10, 26))).toBeNull();
  });
});

describe("this week's credits", () => {
  const at = new Date(2026, 10, 20, 17).getTime() / 1000;
  const now = new Date(2026, 10, 14).getTime();
  const weekly = { kind: "weekly", at } as const;
  const allowance = {
    size: "5,000",
    left: "3,000",
    percent_used: 40,
    used_up: false,
    over: null,
    resets_at: at,
  };
  const used = { ...allowance, left: "0", used_up: true, percent_used: 100 };
  const over = { ...used, over: "1,234 credits" };

  it("says when they refill, and that they are used up", () => {
    expect(weeklyLine(allowance, weekly, now)).toBe(
      "Refills Nov 20 at 5:00 PM.",
    );
    expect(weeklyLine(used, weekly, now)).toBe(
      "Used up. Refills Nov 20 at 5:00 PM.",
    );
  });

  it("says what is owed past them, paid from next week's", () => {
    expect(weeklyLine(over, weekly, now)).toBe(
      "Over by 1,234 credits, paid first from next week's credits. " +
        "Refills Nov 20 at 5:00 PM.",
    );
  });

  it("promises no refill that the summary doesn't", () => {
    expect(weeklyLine(allowance, null, now)).toBeNull();
    expect(weeklyLine(used, null, now)).toBe("Used up.");
  });
});

describe("the extra credits' line", () => {
  const line = (change: Partial<CreditsView>) =>
    extraLine(creditsView(null, change));
  const kept = "Extra credits are kept, and work again";

  it("says when they are used while the plan runs, grace included", () => {
    const used =
      "Used after weekly credits. They carry over from week to week.";
    expect(line({ plan: activePlan(DEC_4) })).toBe(used);
    expect(line({ plan: duePlan(DEC_4) })).toBe(used);
  });

  it("says on Free what the core says of them, if anything", () => {
    const balance = "Your cloud computer runs on them.";
    expect(line({ free: { ...freeView, balance } })).toBe(balance);
    expect(line({ free: freeView })).toBeNull();
  });

  it("says they wait for the payment of a paused plan", () => {
    expect(line({ plan: duePlan(DEC_4, { paused: true }) })).toBe(
      `${kept} once the plan is paid.`,
    );
  });

  it("says they wait for a plan without one, or once it stopped", () => {
    expect(line({ plan: null })).toBe(`${kept} with a plan.`);
    for (const standing of [
      { kind: "broken", on: DEC_4 },
      { kind: "retrying", since: DEC_4, breaks_at: DEC_4 },
    ] as const) {
      expect(line({ plan: planView(standing) })).toBe(`${kept} with a plan.`);
    }
  });
});
