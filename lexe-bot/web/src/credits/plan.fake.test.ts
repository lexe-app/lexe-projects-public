// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import {
  dueCard,
  endedWords,
  headline,
  planKind,
  planOffer,
  renewalLine,
  restartHint,
  termsLine,
  weeklyLine,
} from "./plan";

describe("the Plan panel's words on the fake", () => {
  beforeEach(() => vi.resetModules());

  async function credits(scenario: FakeScenario) {
    const { views } = await startFake(scenario);
    await vi.waitFor(() => expect(views.credits).not.toBeNull(), {
      timeout: 10_000,
    });
    return views.credits!;
  }

  /** A date as the panel keeps it on one line: `Jan 6, 2027`. */
  const date = "[A-Z][a-z]{2} \\d{1,2}(, \\d{4})?";
  const terms = "The plan is $25 a month, and includes 5,000 weekly credits.";
  const cases: [FakeScenario, string, RegExp, RegExp | null][] = [
    [
      "signed_in",
      "subscribed",
      new RegExp(`^Renews on ${date}$`),
      new RegExp(`^Visa ending in 4242 pays \\$25 on ${date}\\.$`),
    ],
    [
      "methods",
      "subscribed",
      new RegExp(`^Renews on ${date}$`),
      new RegExp(`^Alby Hub pays \\$25 on ${date}\\.$`),
    ],
    [
      "plan_renewal_off",
      "subscribed",
      new RegExp(`^Ends on ${date}$`),
      new RegExp(
        `^The plan ends on ${date}\\. Cloud's computer and files are ` +
          `kept until ${date}\\. Your chats won't be deleted\\.$`,
      ),
    ],
    [
      "plan_comped",
      "subscribed",
      new RegExp(`^Free until ${date}$`),
      new RegExp(`^Choose a payment method to keep the plan after ${date}\\.$`),
    ],
    ["plan_due", "subscribed", new RegExp(`^Payment due since ${date}$`), null],
    ["plan_paused", "subscribed", new RegExp(`^Paused since ${date}$`), null],
    ["plan_none", "none", /^$/, null],
    ["computer_deleted", "none", /^$/, null],
    ["plan_ended", "ended", /^$/, null],
  ];

  for (const [scenario, kind, head, renewal] of cases) {
    it(scenario, { timeout: 30_000 }, async () => {
      const view = await credits(scenario);
      expect(planKind(view)).toBe(kind);
      expect(headline(view)).toMatch(head);
      const line = renewalLine(view);
      if (renewal) expect(line).toMatch(renewal);
      else expect(line).toBeNull();
      if (kind === "subscribed") expect(termsLine(view)).toBe(terms);
    });
  }

  it("says a failed try, and when it is tried again", {
    timeout: 30_000,
  }, async () => {
    const due = async (scenario: FakeScenario) => {
      const standing = (await credits(scenario)).plan?.standing;
      if (standing?.kind !== "due") throw new Error(standing?.kind);
      return dueCard(standing.due, false);
    };
    expect(await due("plan_due")).toEqual({
      tone: "warn",
      heading: "Your $25 payment from Alby Hub didn't go through.",
      said: [
        expect.stringMatching(/^Reason: ./),
        expect.stringMatching(/^We'll try again (today|tomorrow|on .+) at /),
      ],
      after: expect.stringMatching(
        new RegExp(`^Everything stays working until ${date}, `),
      ),
    });
    expect(await due("plan_due_card")).toMatchObject({
      heading: "Your $25 card payment didn't go through.",
    });
    expect(await due("plan_paused")).toMatchObject({
      tone: "bad",
      after: expect.stringMatching(
        /^Your agent can't run until the plan is paid\. Pay by /,
      ),
    });
  });

  it("says when an ended plan's computer goes, and what restarting costs", {
    timeout: 30_000,
  }, async () => {
    const view = await credits("plan_ended");
    const standing = view.plan?.standing;
    if (standing?.kind !== "ended") throw new Error(standing?.kind);
    expect(endedWords(standing)).toEqual({
      headline: expect.stringMatching(
        new RegExp(`^Your plan ended on ${date}$`),
      ),
      why: "You turned off renewal.",
      deleted: expect.stringMatching(
        /^Cloud's computer and files will be deleted on or after /,
      ),
    });
    expect(restartHint(standing.comeback, view.offer)).toMatch(
      new RegExp(`^\\$25 pays for the plan from today until ${date}\\.$`),
    );

    // However long ago it ended, a month from today.
    const lapsed = await credits("plan_lapsed");
    const ended = lapsed.plan?.standing;
    if (ended?.kind !== "ended") throw new Error(ended?.kind);
    expect(ended.comeback).toMatchObject({ months: 1, price: "$25" });
    expect(restartHint(ended.comeback, lapsed.offer)).toMatch(
      new RegExp(`^\\$25 pays for the plan from today until ${date}\\.$`),
    );
  });

  // A first payment buys two months, where the plan is to start.
  const starts: FakeScenario[] = [
    "plan_none",
    "checkout_paid",
    "checkout_fails",
    "checkout_expires",
  ];
  for (const scenario of starts) {
    it(`offers two months for one in ${scenario}`, {
      timeout: 30_000,
    }, async () => {
      expect(planOffer((await credits(scenario)).offer)).toEqual({
        price: "$25",
        covers: "for your first two months",
        after: "Then $25 a month. Cancel any time.",
        includes: [
          "Your own cloud computer, storage included",
          "5,000 credits each week. We use these credits before your " +
            "extra credits. Unused weekly credits don't roll over.",
        ],
      });
    });
  }

  it("shows an active plan's weekly credits", {
    timeout: 30_000,
  }, async () => {
    const line = async (scenario: FakeScenario) => {
      const { plan, summary } = await credits(scenario);
      return weeklyLine(plan!.allowance!, summary!.refill);
    };
    expect(await line("signed_in")).toMatch(/^Refills [^.]+\.$/);
    expect(await line("no_credit")).toMatch(/^Used up\. Refills .+\.$/);
    expect(await line("plan_used_up")).toMatch(
      /^Over by 1,234 credits, paid first from next week's credits\. Refills /,
    );
    // No refill is promised while a payment is due.
    expect(await line("plan_due_card")).toBeNull();
  });
});
