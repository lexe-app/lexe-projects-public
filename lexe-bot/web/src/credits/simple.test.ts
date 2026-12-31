import { describe, expect, it } from "vitest";
import { creditSummary } from "../test/credits";
import { balanceLine, composerLimit, refillWhen } from "./simple";

describe("credits near the composer", () => {
  it("distinguishes a partial credit from a zero balance", () => {
    for (const kind of ["normal", "low"] as const) {
      expect(balanceLine(creditSummary({ left: 0, standing: { kind } }))).toBe(
        "Under 1 credit left",
      );
    }
    expect(
      balanceLine(
        creditSummary({
          left: 0,
          standing: { kind: "out", why: "used_up" },
        }),
      ),
    ).toBe("Out of credits");
  });

  it("names the refill on exhausted balances, when one is available", () => {
    const at = new Date(2026, 11, 31, 16).getTime() / 1000;
    const now = new Date(2026, 11, 31, 12).getTime();
    expect(
      composerLimit(
        creditSummary({
          standing: { kind: "out", why: "day_spent" },
          refill: { kind: "daily", at, credits: 100 },
        }),
        now,
      ),
    ).toBe("Out of credits. More at 4:00 PM.");
    expect(
      composerLimit(
        creditSummary({
          standing: { kind: "out", why: "used_up" },
          refill: { kind: "weekly", at },
        }),
        now,
      ),
    ).toBe("Out of credits. Weekly credits refill at 4:00 PM.");
  });
});

describe("the local refill clock", () => {
  it("uses the local date across midnight", () => {
    const at = new Date(2027, 0, 1, 0).getTime() / 1000;
    expect(refillWhen(at, at * 1000 - 1)).toBe("tomorrow at 12:00 AM");
    expect(refillWhen(at, at * 1000)).toBe("at 12:00 AM");
  });

  it("names the local date and year across the date line", () => {
    // The local date could be Jan 1 or Jan 2 for the same Unix timestamp.
    const ms = Date.parse("2027-01-02T03:00:00Z");
    const now = new Date(2026, 11, 29).getTime();
    const date = new Intl.DateTimeFormat("en-US", {
      month: "short",
      day: "numeric",
      year: "numeric",
    }).format(ms);
    const clock = new Intl.DateTimeFormat("en-US", {
      hour: "numeric",
      minute: "2-digit",
    }).format(ms);
    expect(refillWhen(ms / 1000, now)).toBe(`${date} at ${clock}`);
  });
});
