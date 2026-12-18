// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { allowanceLine, planBlock } from "./plan";

describe("the plan block on the fake", () => {
  beforeEach(() => vi.resetModules());

  async function credits(scenario: FakeScenario) {
    const { views } = await startFake(scenario);
    await vi.waitFor(() => expect(views.credits).not.toBeNull(), {
      timeout: 10_000,
    });
    return views.credits!;
  }

  const date = "[A-Z][a-z]{2} \\d{1,2}(, \\d{4})?";
  const manage = ["Manage on Stripe", "Stop renewal"];
  // An active plan's terms, from the offer.
  const terms = /^\$25 a month, with 5,000 credits each week\.$/;
  const renews = [new RegExp(`^Renews on ${date}$`), terms];
  const cases: [FakeScenario, RegExp[], string[]][] = [
    ["signed_in", renews, manage],
    ["plan_none", [], ["Start the plan"]],
    ["plan_used_up", renews, manage],
    [
      "plan_lapsed",
      [
        new RegExp(`^The plan ended on ${date}\\. Pay \\$50 to come back: `),
        new RegExp(`^Pay by ${date} to keep your computer and its files\\.$`),
      ],
      ["Pay $50"],
    ],
    [
      "plan_cancelled",
      [new RegExp(`^Ends on ${date}$`), terms],
      ["Resume renewal", "Manage on Stripe"],
    ],
    [
      "plan_comped",
      [new RegExp(`^Free until ${date}$`), terms],
      ["Add a card"],
    ],
  ];

  for (const [scenario, lines, labels] of cases) {
    it(scenario, { timeout: 30_000 }, async () => {
      const block = planBlock(await credits(scenario));
      expect(block.lines).toEqual(lines.map((l) => expect.stringMatching(l)));
      // Only a plan to start is offered.
      expect(block.offer !== null).toBe(scenario === "plan_none");
      expect(block.actions.map((a) => a.label)).toEqual(labels);
    });
  }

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
      expect(planBlock(await credits(scenario)).offer).toEqual({
        price: "$25",
        covers: "for your first two months",
        after: "Then $25 a month. Cancel any time.",
        includes: [
          "Your own cloud computer, storage included",
          "5,000 credits to use each week",
        ],
      });
    });
  }

  it("shows the allowance of an active plan", { timeout: 30_000 }, async () => {
    const used = (await credits("signed_in")).plan?.allowance;
    expect(allowanceLine(used!)).toMatch(
      /^3,000 of 5,000 credits left · resets /,
    );
    const up = (await credits("no_credit")).plan?.allowance;
    expect(allowanceLine(up!)).toMatch(/^Used up · resets /);
    const over = (await credits("plan_used_up")).plan?.allowance;
    expect(allowanceLine(over!)).toMatch(
      /^Over by 1,234 credits, paid first from the next allowance · \w/,
    );
  });
});
