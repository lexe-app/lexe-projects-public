// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PaymentView } from "../../wasm/lexe_bot_wasm.js";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
}));

const {
  chargingLines,
  expiredLine,
  invoiceAmount,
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
      "lexe.bot didn't answer, so this charge may or may not have gone " +
      "through. Checking again never charges twice.";
    expect(unconfirmedLines(false)).toEqual([line]);
    expect(unconfirmedLines(true)).toEqual([
      line,
      "This stays until your credit can be read again.",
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

describe("pay", () => {
  beforeEach(() => {
    sent.length = 0;
  });

  it("opens Stripe's tab for a card or the portal alone", () => {
    const open = vi.spyOn(window, "open").mockImplementation(() => null);
    pay({ kind: "top_up", cents: 2500, method: "wallet" });
    pay({ kind: "top_up", cents: 2500, method: "invoice" });
    pay({ kind: "plan_checkout", method: "wallet" });
    expect(open).not.toHaveBeenCalled();
    pay({ kind: "plan_checkout", method: "card" });
    pay({ kind: "open_portal" });
    expect(open).toHaveBeenCalledTimes(2);
    expect(sent).toHaveLength(5);
  });
});
