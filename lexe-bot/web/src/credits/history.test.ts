// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  CreditEntryView,
  CreditHistoryView,
  ErrorView,
} from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import {
  entryAmount,
  entryLabel,
  entryWhen,
  historyState,
  kindsNote,
} from "./history";

function entry(change: Partial<CreditEntryView>): CreditEntryView {
  return {
    kind: "compute",
    at: 0,
    day: true,
    micro: -250_000,
    amount: "−250 credits",
    paid: null,
    period: null,
    from: { kind: "allowance" },
    owed: null,
    note: null,
    ...change,
  };
}

function history(change: Partial<CreditHistoryView>): CreditHistoryView {
  return {
    credits: null,
    entries: [],
    more: false,
    loading: false,
    error: null,
    ...change,
  };
}

describe("historyState", () => {
  const error: ErrorView = {
    kind: "network",
    message: "lexe.bot can't be reached",
  };

  it("waits quietly for the first page", () => {
    expect(historyState(null)).toBe("loading");
    expect(historyState(history({ loading: true }))).toBe("loading");
    // Trying again after a failed first page.
    expect(historyState(history({ loading: true, error }))).toBe("loading");
  });

  it("tells a failed first page from an empty history", () => {
    expect(historyState(history({ error }))).toBe("failed");
    expect(historyState(history({}))).toBe("empty");
  });

  it("keeps the rows while a page loads or after one failed", () => {
    const entries = [entry({})];
    expect(historyState(history({ entries, loading: true }))).toBe("entries");
    expect(historyState(history({ entries, error }))).toBe("entries");
  });
});

describe("entryLabel", () => {
  it("names each kind", () => {
    const kinds = [
      "payment",
      "top_up",
      "adjustment",
      "compute",
      "models",
      "web_search",
      "other",
    ];
    const labels = kinds.map((kind) =>
      entryLabel(entry({ kind: kind as CreditEntryView["kind"] })),
    );
    expect(labels).toEqual([
      "Plan",
      "Credit purchase",
      "Adjustment",
      "Cloud's computer",
      "Models",
      "Web search",
      "Other",
    ]);
  });
});

describe("entryWhen", () => {
  const now = Date.UTC(2026, 10, 14, 12);

  it("says a day's sum by its UTC day, with no time", () => {
    // The start of Nov 12 in UTC, which is Nov 11 west of Greenwich.
    const at = Date.UTC(2026, 10, 12) / 1000;
    expect(entryWhen(entry({ at, day: true }), now)).toBe("Nov 12, UTC");
  });

  it("says a payment's date and time", () => {
    const at = Date.UTC(2026, 10, 12, 12) / 1000;
    expect(entryWhen(entry({ at, day: false }), now)).toMatch(
      /^Nov 1[12], \d{1,2}:\d\d [AP]M$/,
    );
  });

  it("says the year of another year's", () => {
    const at = Date.UTC(2025, 11, 30) / 1000;
    expect(entryWhen(entry({ at, day: true }), now)).toBe("Dec 30, 2025, UTC");
  });

  describe("in a language that puts the time first", () => {
    afterEach(() => vi.unstubAllGlobals());

    it("says a payment's time, then its date", () => {
      vi.stubGlobal("navigator", { language: "vi" });
      const at = new Date(2026, 10, 12, 9, 14).getTime() / 1000;
      expect(entryWhen(entry({ at, day: false }), now)).toBe("9:14 12 thg 11");
    });
  });
});

describe("entryAmount", () => {
  const now = Date.UTC(2026, 10, 14, 12);
  const noon = (m: number, d: number) => Date.UTC(2026, m, d, 12) / 1000;

  it("puts what the plan's payment paid in the amount's place", () => {
    const period = { from: noon(10, 12), to: noon(11, 12) };
    const plan = entry({
      kind: "payment",
      amount: null,
      paid: "$25",
      period,
      from: null,
    });
    expect(entryAmount(plan, now)).toEqual({
      amount: "$25",
      paid: null,
      under: "Nov 12 – Dec 12",
    });
  });

  it("says what extra credits paid beside what they bought", () => {
    const topUp = entry({
      kind: "top_up",
      micro: 25_000_000,
      amount: "+25,000 credits",
      paid: "$25",
      from: null,
    });
    expect(entryAmount(topUp, now)).toEqual({
      amount: "+25,000 credits",
      paid: "$25",
      under: null,
    });
  });

  it("says what part of a credit paid what was owed", () => {
    const topUp = (owed: string | null) =>
      entryAmount(
        entry({
          kind: "top_up",
          micro: 10_000_000,
          amount: "+10,000 credits",
          paid: "$10",
          from: null,
          owed,
        }),
        now,
      );
    expect(topUp(null)).toEqual({
      amount: "+10,000 credits",
      paid: "$10",
      under: null,
    });
    expect(topUp("1,234 credits")).toEqual({
      amount: "+10,000 credits",
      paid: "$10",
      under: "1,234 credits paid what was owed",
    });
    expect(topUp("10,000 credits").under).toBe(
      "10,000 credits paid what was owed",
    );
    const adjustment = entry({
      kind: "adjustment",
      day: false,
      micro: 5_000_000,
      amount: "+5,000 credits",
      from: null,
      owed: "1,000 credits",
    });
    expect(entryAmount(adjustment, now)).toEqual({
      amount: "+5,000 credits",
      paid: null,
      under: "1,000 credits paid what was owed",
    });
  });

  it("says where a day's charge came from", () => {
    const allowance = entry({ from: { kind: "allowance" } });
    expect(entryAmount(allowance, now).under).toBe("from weekly credits");
    const both = entry({ from: { kind: "both", credits: "144 credits" } });
    expect(entryAmount(both, now).under).toBe(
      "from weekly credits, and 144 credits from extra credits",
    );
    const credits = entry({ from: { kind: "credits" } });
    expect(entryAmount(credits, now)).toEqual({
      amount: "−250 credits",
      paid: null,
      under: null,
    });
  });
});

describe("the credit history on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 20 });

  it("reads a page at a time, newest first", { timeout: 30_000 }, async () => {
    const { views, dispatch } = await startFake("signed_in");
    await until(() => expect(views.credits).not.toBeNull());
    expect(historyState(views.creditHistory)).toBe("loading");

    dispatch({ kind: "open_credits" });
    await until(() =>
      expect(historyState(views.creditHistory)).toBe("entries"),
    );
    const first = views.creditHistory!;
    expect(first.more).toBe(true);
    expect(first.credits?.balance).toBe("12,345 credits");
    const ats = first.entries.map((e) => e.at);
    expect(ats).toEqual([...ats].sort((a, b) => b - a));
    // A day with both compute and models is two rows, each in words.
    const [compute, models] = first.entries;
    expect([entryLabel(compute), entryLabel(models)]).toEqual([
      "Cloud's computer",
      "Models",
    ]);
    expect(compute.at).toBe(models.at);
    expect(compute.amount).toMatch(/^−[\d,]+ credits?$/);
    const payment = first.entries.find((e) => e.kind === "payment");
    expect(payment?.amount).toBeNull();
    expect(payment?.paid).toBe("$25");
    expect(entryAmount(payment!)).toEqual({
      amount: "$25",
      paid: null,
      under: expect.stringMatching(/^\w{3} \d{1,2}(, \d{4})? – \w{3} \d{1,2}/),
    });
    const topUp = first.entries.find((e) => e.kind === "top_up");
    expect(entryAmount(topUp!)).toEqual({
      amount: "+25,000 credits",
      paid: "$25",
      under: "1,234 credits paid what was owed",
    });
    const split = first.entries.find((e) => e.from?.kind === "both");
    expect(entryAmount(split!).under).toMatch(
      /^from weekly credits, and (under 1 credit|[\d,]+ credits?) from extra credits$/,
    );

    // The rows stay while the next page loads, which follows them.
    const length = first.entries.length;
    await read("more_credits");
    const both = views.creditHistory!.entries;
    expect(both.length).toBeGreaterThan(length);
    expect(both.slice(0, length)).toEqual(first.entries);
    expect(both[length].at).toBeLessThanOrEqual(first.entries[length - 1].at);

    // A refresh reads the first page again, in the rows' place.
    await read("refresh_credits");
    expect(views.creditHistory?.entries).toEqual(first.entries);

    /** Reads a page, checking the rows stay until it comes. */
    async function read(kind: "more_credits" | "refresh_credits") {
      const rows = views.creditHistory!.entries;
      dispatch({ kind });
      await until(() => expect(views.creditHistory?.loading).toBe(true));
      expect(views.creditHistory?.entries).toEqual(rows);
      await until(() => expect(views.creditHistory?.loading).toBe(false));
    }
  });

  it("says why a page failed, and reads it again", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch } = await startFake("credits_fail");
    dispatch({ kind: "open_credits" });
    await until(() => expect(historyState(views.creditHistory)).toBe("failed"));
    expect(views.creditHistory?.error?.message).toBeTruthy();

    // "Try again" with no rows reads the first page.
    dispatch({ kind: "refresh_credits" });
    await until(() =>
      expect(historyState(views.creditHistory)).toBe("entries"),
    );
    const rows = views.creditHistory!.entries;
    expect(views.creditHistory?.error).toBeNull();

    // "Load more" fails with the rows kept; trying again reads the page.
    dispatch({ kind: "more_credits" });
    await until(() => expect(views.creditHistory?.error).not.toBeNull());
    expect(views.creditHistory?.entries).toEqual(rows);
    expect(historyState(views.creditHistory)).toBe("entries");
    dispatch({ kind: "more_credits" });
    await until(() =>
      expect(views.creditHistory?.entries.length).toBeGreaterThan(rows.length),
    );
    expect(views.creditHistory?.error).toBeNull();
  });

  it("says an account out of credit", { timeout: 30_000 }, async () => {
    const { views, dispatch } = await startFake("no_credit");
    await until(() => expect(views.credits).not.toBeNull());
    expect(views.credits).toMatchObject({
      balance: "−420 credits",
      summary: { standing: { kind: "out", why: "below_zero" } },
    });
    dispatch({ kind: "open_credits" });
    await until(() =>
      expect(historyState(views.creditHistory)).toBe("entries"),
    );
    expect(views.creditHistory?.credits?.summary?.standing).toEqual({
      kind: "out",
      why: "below_zero",
    });
  });
});

describe("kindsNote", () => {
  it("says what a web search costs where the offer says", () => {
    expect(kindsNote(null)).toMatch(/your agent's web searches cost\.$/);
    expect(kindsNote("75 credits")).toMatch(
      /your agent's web searches cost, 75 credits each\.$/,
    );
  });
});
