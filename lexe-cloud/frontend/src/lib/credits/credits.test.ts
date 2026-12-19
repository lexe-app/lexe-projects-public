import { describe, expect, it } from "vitest";
import type { LedgerEntry } from "./api";
import { label, when } from "./ledger";
import { parseSignedUsd, parseUsd, priceList, sats, usd } from "./money";

describe("money", () => {
  it("shows cents as dollars", () => {
    expect(usd(500)).toBe("$5.00");
    expect(usd(5)).toBe("$0.05");
    expect(usd(-42)).toBe("-$0.42");
    expect(usd(123_456)).toBe("$1,234.56");
    expect(sats(5000)).toBe("5,000 sats");
  });

  it("lists a desktop's prices, data sent once it has one", () => {
    const prices = {
      awake_hour_cents: 10,
      disk_gb_month_cents: 20,
      data_gb_cents: 0,
      service_only_awake_hour_cents: 2,
    };
    expect(priceList(prices)).toBe("10¢ an hour awake, 20¢ a GB-month of disk");
    expect(priceList({ ...prices, data_gb_cents: 9 })).toBe(
      "10¢ an hour awake, 20¢ a GB-month of disk, 9¢ a GB sent",
    );
  });

  it("parses typed dollars", () => {
    expect(parseUsd("5")).toBe(500);
    expect(parseUsd(" $5.5 ")).toBe(550);
    expect(parseUsd("1,000.05")).toBe(100_005);
    for (const bad of ["", "5.555", "-5", "five", "."]) {
      expect(parseUsd(bad)).toBeUndefined();
    }
  });

  it("parses typed dollars, either way", () => {
    expect(parseSignedUsd("1,000")).toBe(100_000);
    expect(parseSignedUsd(" -25.5 ")).toBe(-2550);
    expect(parseSignedUsd("-$1,000")).toBe(-100_000);
    for (const bad of ["", "-", "--5", "$-5", "+5", "-5.555"]) {
      expect(parseSignedUsd(bad)).toBeUndefined();
    }
  });
});

describe("ledger labels", () => {
  const entry = (
    kind: LedgerEntry["kind"],
    note: string | null = null,
  ): LedgerEntry => ({
    id: 1,
    cents: kind === "usage" ? -1 : 500,
    kind,
    provider: kind === "topup" ? "lexe" : null,
    note,
    created_at: 1_700_000_000,
  });

  it("names each kind of entry", () => {
    expect(label(entry("topup"))).toBe("Top-up (Lightning)");
    expect(label(entry("usage", "Data sent"))).toBe("Data sent");
    expect(label(entry("adjustment", "Team access"))).toBe(
      "Adjustment: Team access",
    );
  });

  it("dates usage by its UTC day", () => {
    // 2023-11-15 02:00 UTC, still the 14th west of UTC.
    const at = 1_700_013_600;
    expect(when({ ...entry("usage"), created_at: at })).toMatch(
      /\b15\b.*, UTC$/,
    );
    expect(when({ ...entry("topup"), created_at: at })).not.toMatch(/UTC/);
  });
});
