// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { creditLine } from "./out";

describe("out of credit on the fake", () => {
  beforeEach(() => vi.resetModules());

  const cases: [FakeScenario, RegExp | null, string][] = [
    ["signed_in", null, "15,345 credits"],
    ["plan_none", /^lexe\.bot needs its plan to run/, "No plan"],
    ["plan_lapsed", /^The plan has lapsed\. Restart it/, "Plan lapsed"],
    ["plan_ended", /^The plan has lapsed\. Restart it/, "Plan lapsed"],
    ["plan_paused", /^The plan has lapsed\. Pay what it owes/, "Plan lapsed"],
    [
      "plan_used_up",
      /^This week's subscription credits are used up/,
      "Out of credits",
    ],
    [
      "no_credit",
      /^Your balance is 420 credits below zero\. Buy extra credits to go on\.$/,
      "Credit below zero",
    ],
  ];

  for (const [scenario, notice, line] of cases) {
    it(scenario, { timeout: 30_000 }, async () => {
      const { views } = await startFake(scenario);
      await vi.waitFor(() => expect(views.credits).not.toBeNull(), {
        timeout: 10_000,
      });
      const credits = views.credits!;
      if (notice) expect(credits.why_out_message).toMatch(notice);
      else expect(credits.why_out_message).toBeNull();
      expect(creditLine(credits)).toBe(line);
    });
  }
});
