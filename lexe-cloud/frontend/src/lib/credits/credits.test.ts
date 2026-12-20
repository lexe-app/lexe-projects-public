import { describe, expect, it } from "vitest";
import type { ConnectedWallet, LedgerEntry, TopupState } from "./api";
import { label, when } from "./ledger";
import { parseSignedUsd, parseUsd, priceList, sats, usd } from "./money";
import {
  flowText,
  lastRefillText,
  refilling,
  refillRule,
  sentence,
} from "./refills";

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

describe("refills", () => {
  const wallet = (over: Partial<ConnectedWallet> = {}): ConnectedWallet => ({
    connected_at: 1_700_000_000,
    target_cents: 1000,
    refills_on: true,
    failure: null,
    last_refill: null,
    ...over,
  });
  const refill = (state: TopupState) => ({
    cents: 750,
    state,
    created_at: 1_700_000_000,
  });

  it("says when a refill is due, and to what", () => {
    expect(refillRule(1000)).toBe(
      "When your credit falls below $5.00, your Lexe wallet tops it up to $10.00.",
    );
    // Below half of an odd target: a balance of 500 is below 500.5.
    expect(refillRule(1001)).toContain("below $5.01,");
  });

  it("follows a refill that is due or being paid", () => {
    expect(refilling(wallet(), 499)).toBe(true);
    expect(refilling(wallet(), 500)).toBe(false);
    expect(refilling(wallet(), -200)).toBe(true);
    const paying = wallet({ last_refill: refill("pending") });
    expect(refilling(paying, 900)).toBe(true);
    expect(refilling({ ...paying, refills_on: false }, 0)).toBe(false);
  });

  it("says how the last refill went", () => {
    expect(lastRefillText(refill("pending"))).toBe(
      "Refilling $7.50 from your wallet…",
    );
    expect(lastRefillText(refill("paid"))).toMatch(
      /^Last refill: \$7\.50, on /,
    );
    expect(lastRefillText(refill("expired"))).toMatch(/, wasn't paid\.$/);
  });

  it("says why a flow didn't connect", () => {
    expect(flowText({ state: "expired", detail: null })).toBe(
      "This request expired.",
    );
    expect(flowText({ state: "rejected", detail: null })).toBe(
      "You declined in the Lexe app.",
    );
    const says = 'Your wallet says: "No"';
    expect(flowText({ state: "rejected", detail: says })).toBe(`${says}.`);
  });

  it("ends a wallet's words as a sentence", () => {
    expect(sentence('Your wallet says: "Wallet is empty"')).toBe(
      'Your wallet says: "Wallet is empty".',
    );
    expect(sentence('Your wallet says: "Try again."')).toBe(
      'Your wallet says: "Try again."',
    );
    expect(sentence("Connect your wallet again.")).toBe(
      "Connect your wallet again.",
    );
  });

  it("labels a refill by its note", () => {
    const entry: LedgerEntry = {
      id: 1,
      cents: 750,
      kind: "topup",
      provider: "lexe",
      note: "Refill from your Lexe wallet",
      created_at: 1_700_000_000,
    };
    expect(label(entry)).toBe("Refill from your Lexe wallet");
  });
});
