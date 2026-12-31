// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

describe("out of credit on the fake", () => {
  beforeEach(() => vi.resetModules());

  const cases: [FakeScenario, RegExp | null][] = [
    ["signed_in", null],
    ["plan_none", /^lexe\.bot needs a plan to run/],
    ["plan_lapsed", /^Your plan has lapsed\. Restart the plan/],
    ["plan_ended", /^Your plan has lapsed\. Restart the plan/],
    ["plan_paused", /^Your plan has lapsed\. Pay for a month/],
    ["plan_used_up", /^This week's credits are used up/],
    [
      "no_credit",
      /^Your balance is 420 credits below zero\. Buy extra credits to go on\.$/,
    ],
  ];

  for (const [scenario, notice] of cases) {
    it(scenario, { timeout: 30_000 }, async () => {
      const { views } = await startFake(scenario);
      await vi.waitFor(() => expect(views.credits).not.toBeNull(), {
        timeout: 10_000,
      });
      const credits = views.credits!;
      if (notice) expect(credits.why_out_message).toMatch(notice);
      else expect(credits.why_out_message).toBeNull();
    });
  }
});
