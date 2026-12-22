import { describe, expect, it } from "vitest";
import type { WhyOut } from "../../wasm/lexe_bot_wasm.js";
import { creditsView as credits, freeView } from "../test/credits";
import { creditLine, needsPlan, standing } from "./out";

describe("creditLine", () => {
  it("says why while out of credit, else what may be spent", () => {
    const cases: [WhyOut | null, string][] = [
      ["no_plan", "No plan"],
      ["broken", "No plan"],
      ["lapsed", "Plan lapsed"],
      ["ended", "Plan lapsed"],
      ["used_up", "Out of credits"],
      ["below_zero", "Credit below zero"],
      ["unknown", "0 credits"],
      [null, "17,345 credits"],
    ];
    for (const [why, line] of cases) {
      expect(creditLine(credits(why))).toBe(line);
    }
  });
});

describe("standing", () => {
  it("knows nothing until the credit is read", () => {
    expect(standing(null)).toBe("unread");
    expect(needsPlan(standing(null))).toBe(false);
  });

  it("needs the plan without one, or with it lapsed", () => {
    const cases: [WhyOut | null, string, boolean][] = [
      [null, "ready", false],
      ["no_plan", "start", true],
      ["broken", "start", true],
      ["lapsed", "come_back", true],
      ["ended", "come_back", true],
      ["used_up", "out", false],
      ["below_zero", "out", false],
      ["unknown", "out", false],
    ];
    for (const [why, at, plan] of cases) {
      expect(standing(credits(why))).toBe(at);
      expect(needsPlan(standing(credits(why)))).toBe(plan);
    }
  });
});

describe("on the free tier", () => {
  it("reads its own line, out or not", () => {
    const left = freeView("62 free credits left today");
    expect(creditLine(credits(null, { free: left }))).toBe(left.line);
    const spent = freeView("0 free credits left today");
    expect(creditLine(credits("day_spent", { free: spent }))).toBe(spent.line);
  });

  it("is out for the day's credits alone", () => {
    for (const why of ["day_spent", "door", "sign_in"] as const) {
      expect(standing(credits(why))).toBe("free_out");
      expect(needsPlan(standing(credits(why)))).toBe(false);
    }
  });

  it("is out for a debt the day's credits don't pay", () => {
    const free = freeView("0 free credits left today");
    expect(standing(credits("below_zero", { free }))).toBe("free_out");
  });

  it("is out on Cloud for its computer's spent credits", () => {
    const free = freeView("62 free credits left today");
    const out = credits("computer_spent", { free });
    expect(standing(out)).toBe("free_out");
    expect(creditLine(out)).toBe(free.line);
  });
});
