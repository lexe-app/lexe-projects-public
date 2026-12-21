import { describe, expect, it } from "vitest";
import type { AllowanceView } from "../../wasm/lexe_bot_wasm.js";
import { time } from "../lib/format";
import { creditsView, freeView } from "../test/credits";
import { allowanceLine } from "./plan";
import { summary } from "./summary";

describe("the credit page's first lines, by the account's state", () => {
  // Nov 20, 5:00 PM UTC, seen from Nov 14.
  const resets_at = Date.UTC(2026, 10, 20, 17) / 1000;
  const now = Date.UTC(2026, 10, 14, 12);
  const usedUp =
    "This week's credits are used up. Buy extra credits to go " +
    "on now, or wait for the weekly credits to reset.";
  const noPlan = "lexe.bot needs a plan to run. Start the plan to go on.";

  // The core's words for each state, as its tests have them, and what the
  // page says first, then the allowance's line before its reset. The app's
  // credits_test has the same rows.
  const STATES: {
    state: string;
    why: string | null;
    spendable: string;
    from: string | null;
    allowance: Pick<AllowanceView, "left" | "used_up" | "over"> | null;
    top: string[];
    line: string | null;
  }[] = [
    {
      state: "a fresh week",
      why: null,
      spendable: "5,000 credits",
      from:
        "5,000 of this week's 5,000 weekly credits are left, and 0 are " +
        "extra credits.",
      allowance: { left: "5,000", used_up: false, over: null },
      top: [
        "You have 5,000 credits",
        "5,000 of this week's 5,000 weekly credits are left, and 0 are extra " +
          "credits.",
      ],
      line: "5,000 of 5,000 credits left · resets ",
    },
    {
      state: "a week part used",
      why: null,
      spendable: "3,515 credits",
      from:
        "3,515 of this week's 5,000 weekly credits are left, and 0 are " +
        "extra credits.",
      allowance: { left: "3,515", used_up: false, over: null },
      top: [
        "You have 3,515 credits",
        "3,515 of this week's 5,000 weekly credits are left, and 0 are extra " +
          "credits.",
      ],
      line: "3,515 of 5,000 credits left · resets ",
    },
    {
      state: "under a credit left",
      why: null,
      spendable: "under 1 credit",
      from: null,
      allowance: { left: "0", used_up: true, over: null },
      top: ["You have under 1 credit"],
      line: "Used up · resets ",
    },
    {
      state: "the allowance used up",
      why: usedUp,
      spendable: "0 credits",
      from: null,
      allowance: { left: "0", used_up: true, over: null },
      top: [usedUp],
      line: "Used up · resets ",
    },
    {
      state: "owing past it, with credits added",
      why: null,
      spendable: "7,999 credits",
      from:
        "None of this week's 5,000 weekly credits are left, and 10,000 " +
        "are extra credits, less the 2,001 you owe.",
      allowance: { left: "0", used_up: true, over: "2,001 credits" },
      top: [
        "You have 7,999 credits",
        "None of this week's 5,000 weekly credits are left, and 10,000 are " +
          "extra credits, less the 2,001 you owe.",
      ],
      line: "Over by 2,001 credits, paid first from next week's credits · ",
    },
    {
      state: "no plan",
      why: noPlan,
      spendable: "0 credits",
      from: null,
      allowance: null,
      top: [noPlan],
      line: null,
    },
  ];

  for (const { state, why, spendable, from, allowance, top, line } of STATES) {
    it(state, () => {
      const credits = creditsView(null, {
        out_of_credit: why !== null,
        why_out_message: why,
        spendable,
        spendable_from: from,
      });
      const said = summary(credits);
      if (said.kind === "free") throw new Error("Not on the free tier");
      const lines =
        said.kind === "out"
          ? [said.why]
          : [said.left, said.from].filter((line) => line !== null);
      expect(lines).toEqual(top);
      if (!allowance) {
        expect(line).toBeNull();
        return;
      }
      const shown = allowanceLine(
        {
          ...allowance,
          size: "5,000",
          percent_used: allowance.used_up ? 100 : 0,
          resets_at,
        },
        now,
      );
      expect(shown.startsWith(line!)).toBe(true);
      expect(shown.slice(line!.length)).toMatch(
        /^Nov 2[01], \d{1,2}:00 [AP]M$/,
      );
    });
  }
});

describe("the credit page's first lines on the free tier", () => {
  const waits =
    "Today's trials are all taken. Yours, 2,500 credits, arrives on a later " +
    "day. There is nothing more to do.";

  it("leads with the day, at the device's time, then the trial", () => {
    const at = Date.UTC(2026, 10, 15);
    const before = "62 of 100 free credits left today. They go back to 100 at ";
    const lead = { before, at, after: "." };
    const free = freeView("62 free credits left today", { lead, trial: waits });
    expect(summary(creditsView(null, { free }))).toEqual({
      kind: "free",
      lead: `${before}${time(at)}.`,
      trial: waits,
    });
  });

  it("says why it is paused for a reason it doesn't know", () => {
    const free = freeView("Free");
    expect(summary(creditsView("unknown", { free }))).toEqual({
      kind: "free",
      lead: "Out: unknown.",
      trial: null,
    });
  });
});
