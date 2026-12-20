import { afterEach, describe, expect, it, vi } from "vitest";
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
  creditsView,
  duePlan,
  planView,
  VISA,
  walletView,
} from "../test/credits";
import {
  allowanceLine,
  appleRenews,
  appleRetryCard,
  dueCard,
  endedWords,
  freeTimeEnding,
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
    "5,000 credits to use each week",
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

  it("says what restarting it pays for: a month, or every month since", () => {
    const { offer } = credits(null);
    const on = noon(9, 4);
    expect(restartHint(comeback, offer, on, now)).toBe(
      `$25 pays for the plan until ${kept("Dec 14")}.`,
    );
    const two = { ...comeback, months: 2, price: "$50" };
    expect(restartHint(two, offer, on, now)).toBe(
      `$50 pays for 2 months, from ${kept("Oct 4")} to ${kept("Dec 14")}.`,
    );
    const free = { ...offer, plan_free_months: 1 };
    expect(restartHint(comeback, free, on, now)).toBe(
      `$25 pays for the plan until ${kept("Dec 14")}. You get your first ` +
        "two months for the price of one.",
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

  it("says its terms, and a first payment's months free", () => {
    const { offer } = credits(null);
    expect(termsLine(offer)).toBe(
      "The plan is $25 a month, and includes 5,000 weekly credits.",
    );
    expect(termsLine({ ...offer, plan_free_months: 1 })).toBe(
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
  /** Noon UTC on `day` of `month` (10 for November) of 2026, in unix ms. */
  const at = (month: number, day: number) => Date.UTC(2026, month, day, 12);
  const free = activePlan(DEC_4, { free: true, renews: false });
  const comped = credits(free, {
    methods: { card: null, wallets: [], plan: null, top_up: null },
  });
  const ends =
    "Your free plan ends Dec 4. Add a payment method to keep the plan.";

  it("says so in its last 7 days, and on the last that it is today", () => {
    expect(freeTimeEnding(comped, at(10, 26))).toBeNull();
    expect(freeTimeEnding(comped, at(10, 27))).toBe(ends);
    expect(freeTimeEnding(comped, at(11, 3))).toBe(ends);
    expect(freeTimeEnding(comped, at(11, 4))).toBe(
      "Your free plan ends today. Add a payment method to keep the plan.",
    );
    // The plan is over.
    expect(freeTimeEnding(comped, at(11, 5))).toBeNull();

    // Counted across a month and a year, dated as `day` dates it.
    const jan3 = { ...comped, plan: activePlan(JAN_3, { free: true }) };
    expect(freeTimeEnding(jan3, at(11, 26))).toBeNull();
    expect(freeTimeEnding(jan3, at(11, 27))).toBe(
      "Your free plan ends Jan 3, 2027. Add a payment method to keep the plan.",
    );
  });

  it("says nothing of a plan something would renew", () => {
    const day = at(11, 3);
    expect(freeTimeEnding(credits(activePlan(DEC_4)), day)).toBeNull();
    // A method picked for it, and the switch on.
    const renewed = credits(activePlan(DEC_4, { free: true }));
    expect(freeTimeEnding(renewed, day)).toBeNull();
    // Picked, but off, or unable to pay: nothing renews it.
    const off = credits(free);
    expect(freeTimeEnding(off, day)).toBe(ends);
    const revoked = methods({ wallets: [walletView(1, { pays: false })] });
    const unable = credits(activePlan(DEC_4, { free: true }), {
      methods: revoked,
    });
    expect(freeTimeEnding(unable, day)).toBe(ends);
  });

  it("says it by a new chat's greeting in place of saying it is free", () => {
    expect(freeTimeLine(comped, 0, at(10, 26))).toBe(
      "lexe.bot is free for you until Dec 4.",
    );
    expect(freeTimeLine(comped, 0, at(11, 3))).toBe(ends);
    expect(freeTimeLine(comped, 1, at(11, 3))).toBeNull();
    expect(freeTimeLine(credits(activePlan(DEC_4)), 0, at(10, 26))).toBeNull();
    expect(freeTimeLine(null, 0, at(10, 26))).toBeNull();
  });
});

describe("this week's credits", () => {
  afterEach(() => vi.unstubAllGlobals());
  const allowance = {
    size: "5,000",
    left: "3,000",
    percent_used: 40,
    used_up: false,
    over: null,
    resets_at: new Date(2026, 10, 20, 17).getTime() / 1000,
  };
  const local = new Date(2026, 10, 14).getTime();

  it("says what is left, or that they're used up, and when they reset", () => {
    expect(allowanceLine(allowance, local)).toMatch(
      /^3,000 of 5,000 credits left · resets Nov 20, 5:00 PM$/,
    );
    const used = { ...allowance, left: "0", used_up: true, percent_used: 100 };
    expect(allowanceLine(used, local)).toBe("Used up · resets Nov 20, 5:00 PM");
  });

  it("says what is owed past them, paid from next week's", () => {
    const over = { ...allowance, used_up: true, over: "1,234 credits" };
    expect(allowanceLine(over, local)).toBe(
      "Over by 1,234 credits, paid first from next week's credits · " +
        "Nov 20, 5:00 PM",
    );
  });

  it("says its reset as the browser's language joins a day and a time", () => {
    vi.stubGlobal("navigator", { language: "vi" });
    expect(allowanceLine(allowance, local)).toBe(
      "3,000 of 5,000 credits left · resets 17:00 20 thg 11",
    );
  });
});
