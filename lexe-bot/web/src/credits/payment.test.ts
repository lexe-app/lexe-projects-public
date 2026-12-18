// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PaymentView } from "../../wasm/lexe_bot_wasm.js";
import { creditsView } from "../test/credits";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
}));

const {
  chargingLines,
  expiredLine,
  failureWords,
  invoiceAmount,
  paidWords,
  pay,
  startingLine,
  timeLeft,
  unconfirmedLines,
} = await import("./payment");

function payment(change: Partial<PaymentView> = {}): PaymentView {
  return {
    purpose: "top_up",
    method: "wallet",
    price: "$25",
    months: null,
    buys: "25,000 credits",
    sats: null,
    state: { kind: "charging" },
    wallet: null,
    ...change,
  };
}

describe("a payment's panel", () => {
  it("says Stripe opens for a card, or else starts", () => {
    expect(startingLine(payment({ method: "card" }))).toBe("Opening Stripe…");
    expect(startingLine(null)).toBe("Opening Stripe…");
    expect(startingLine(payment())).toBe("Starting…");
    expect(startingLine(payment({ method: "invoice" }))).toBe("Starting…");
  });

  it("says the wallet is charged, and how many sats once known", () => {
    expect(chargingLines(payment())).toEqual(["Charging your wallet…"]);
    expect(chargingLines(payment({ sats: 25_000 }))).toEqual([
      "Charging your wallet…",
      "25,000 sats",
    ]);
  });

  it("says a charge with no answer may have gone through", () => {
    const line =
      "lexe.bot's server didn't respond, so this charge may or may not have " +
      "gone through. Checking again never charges twice.";
    expect(unconfirmedLines(false)).toEqual([line]);
    expect(unconfirmedLines(true)).toEqual([
      line,
      "This message stays until lexe.bot can check your credit again.",
    ]);
  });

  it("says what an invoice asks for, and the time left on it", () => {
    expect(invoiceAmount(payment({ method: "invoice" }), 25_000)).toBe(
      "25,000 sats ($25)",
    );
    const at = Date.UTC(2026, 10, 15, 12) / 1000;
    expect(timeLeft(at, (at - 600) * 1000)).toBe("10:00");
    expect(timeLeft(at, (at - 599.5) * 1000)).toBe("10:00");
    expect(timeLeft(at, (at - 59) * 1000)).toBe("0:59");
    expect(timeLeft(at, (at + 5) * 1000)).toBe("0:00");
  });

  it("says what expired: an invoice, a charge or Stripe's page", () => {
    expect(expiredLine(payment({ method: "invoice" }))).toBe(
      "This invoice expired unpaid.",
    );
    expect(expiredLine(payment())).toBe("This charge expired unpaid.");
    expect(expiredLine(payment({ method: "card" }))).toBe(
      "The payment page expired. Nothing was charged.",
    );
  });
});

describe("what a payment came to", () => {
  const now = Date.UTC(2026, 10, 14, 12);
  const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;

  it("says what was paid for, and until when", () => {
    const paid = (paid_until: number | null) =>
      ({ kind: "paid", paid_until }) as const;
    const plan = payment({ purpose: "plan", state: paid(DEC_4) });
    expect(paidWords(plan, now)).toBe("Paid. The plan is paid until Dec 4.");
    expect(paidWords({ ...plan, state: paid(null) }, now)).toBe("Paid.");
    const extra = payment({ state: paid(null) });
    expect(paidWords(extra, now)).toBe("Paid. 25,000 credits were added.");
    const card = payment({ purpose: "card", price: null, state: paid(null) });
    expect(paidWords(card, now)).toBe("Your payment method is saved.");
  });

  it("says what didn't go through, by what, and why", () => {
    const failed = (why: string | null) =>
      ({
        kind: "failed",
        error: { kind: "other", message: why ?? "Failed" },
        why,
      }) as const;
    const byWallet = payment({
      purpose: "plan",
      wallet: "Alby Hub",
      state: failed("Not enough funds in your wallet."),
    });
    expect(failureWords(byWallet)).toEqual({
      heading: "Your $25 payment from Alby Hub didn't go through.",
      lines: ["Reason: Not enough funds in your wallet."],
    });
    // The server gave no reason: only that it didn't go through.
    const card = payment({ method: "card", state: failed(null) });
    expect(failureWords(card)).toEqual({
      heading: "Your $25 card payment didn't go through.",
      lines: [],
    });
    const saved = payment({ purpose: "card", method: "card", price: null });
    expect(failureWords({ ...saved, state: failed(null) }).heading).toBe(
      "The card wasn't added.",
    );
    // A wallet whose name isn't known, an invoice, or no price yet.
    expect(failureWords({ ...byWallet, wallet: null }).heading).toBe(
      "Your $25 payment didn't go through.",
    );
    const invoice = payment({ method: "invoice", state: failed(null) });
    expect(failureWords(invoice).heading).toBe(
      "Your $25 payment didn't go through.",
    );
    expect(failureWords({ ...byWallet, price: null }).heading).toBe(
      "Your payment from Alby Hub didn't go through.",
    );
  });
});

describe("pay", () => {
  beforeEach(() => {
    sent.length = 0;
  });

  it("opens Stripe's tab for the card or the portal alone", () => {
    const open = vi.spyOn(window, "open").mockImplementation(() => null);
    const none = creditsView(null);
    const saved = creditsView(null, {
      methods: {
        card: { name: "Visa" },
        wallets: [],
        plan: null,
        top_up: null,
      },
    });
    const wallet = { kind: "wallet", id: 1 } as const;
    const card = { kind: "card" } as const;
    pay({ kind: "buy_credits", cents: 2500, by: wallet }, none);
    pay({ kind: "buy_credits", cents: 2500, by: { kind: "invoice" } }, none);
    pay({ kind: "pay_plan", by: wallet }, none);
    pay({ kind: "set_plan_method", by: card }, saved);
    // "Retry now" has no click's tab: the card is charged, or a link shows.
    pay({ kind: "retry_plan" }, saved);
    expect(open).not.toHaveBeenCalled();
    pay({ kind: "pay_plan", by: card }, saved);
    pay({ kind: "buy_credits", cents: 2500, by: card }, saved);
    pay({ kind: "set_plan_method", by: card }, none);
    pay({ kind: "add_card" }, none);
    pay({ kind: "open_portal" }, saved);
    expect(open).toHaveBeenCalledTimes(5);
    expect(sent).toHaveLength(10);
  });
});
