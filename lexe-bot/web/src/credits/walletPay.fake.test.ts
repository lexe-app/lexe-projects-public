// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  CreditsView,
  FakeScenario,
  PaymentView,
} from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import {
  chargingLines,
  expiredLine,
  invoiceAmount,
  paidWords,
  retry,
  timeLeft,
} from "./payment";
import { planBlock } from "./plan";

describe("paying by wallet or invoice, on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 10 });

  async function start(scenario: FakeScenario) {
    const fake = await startFake(scenario);
    const credits = () => fake.views.credits as CreditsView;
    const payment = () => credits().payment as PaymentView;
    await until(() => expect(fake.views.credits).not.toBeNull());
    const reach = (kind: string) =>
      until(() => expect(credits().payment?.state.kind).toBe(kind));
    const labels = () => planBlock(credits()).actions.map((a) => a.label);
    /** Connects Lexe's wallet, as its app approves 3 s on. */
    const connect = async () => {
      fake.dispatch({ kind: "connect_lexe" });
      await until(() => expect(credits().wallet).not.toBeNull());
    };
    return { ...fake, credits, payment, reach, labels, connect };
  }

  it("charges the wallet for the plan", { timeout: 30_000 }, async () => {
    const { dispatch, credits, payment, reach, labels } =
      await start("wallet_charge_slow");
    expect(labels()).toEqual(["Start the plan", "Start the plan from wallet"]);
    dispatch({ kind: "plan_checkout", method: "wallet" });
    await reach("charging");
    expect(chargingLines(payment())[0]).toBe("Charging your wallet…");
    await reach("paid");
    expect(paidWords(payment())).toMatch(/^Paid\. The plan is paid until /);
    dispatch({ kind: "dismiss_payment" });
    await until(() => expect(credits().plan?.renews_by).toBe("wallet"));
    expect(planBlock(credits()).lines).toEqual([
      expect.stringMatching(/^Renews on \w+ \d+(, \d{4})? from your wallet$/),
      "$25 a month, with 5,000 credits each week.",
    ]);
  });

  it("says why the wallet refused, and tries again", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, payment, reach } = await start("wallet_charge_fails");
    dispatch({ kind: "plan_checkout", method: "wallet" });
    await reach("charging");
    await reach("failed");
    const state = payment().state;
    expect(state.kind === "failed" && state.error.message).not.toBe("");
    expect(retry(payment())).toEqual({
      kind: "plan_checkout",
      method: "wallet",
    });
  });

  it("shows an invoice, then its payment", { timeout: 30_000 }, async () => {
    const { dispatch, credits, payment, reach } = await start("invoice_paid");
    expect(credits().can.top_up_by).toContain("invoice");
    const { pay } = await import("./payment");
    pay({ kind: "top_up", cents: 2500, method: "invoice" });
    await reach("invoice");
    const state = payment().state;
    if (state.kind !== "invoice") throw new Error(state.kind);
    expect(invoiceAmount(payment(), state.sats)).toMatch(
      /^[\d,]+ sats \(\$25\)$/,
    );
    expect(timeLeft(state.expires_at)).toMatch(/^\d{1,2}:\d\d$/);
    const wasm = await import("../../wasm/lexe_bot_wasm.js");
    expect(wasm.qrCode(state.invoice)).not.toBeNull();
    await reach("paid");
    expect(paidWords(payment())).toBe("Paid. 25,000 credits added.");
    dispatch({ kind: "dismiss_payment" });
  });

  it("asks for a new invoice once one expired", {
    timeout: 30_000,
  }, async () => {
    const { payment, reach } = await start("invoice_expires");
    // The page's module, which remembers the top-up it asked for.
    const { pay, retry } = await import("./payment");
    pay({ kind: "top_up", cents: 2500, method: "invoice" });
    await reach("invoice");
    await reach("expired");
    expect(expiredLine(payment())).toBe("This invoice expired unpaid.");
    expect(retry(payment())).toEqual({
      kind: "top_up",
      cents: 2500,
      method: "invoice",
    });
  });

  it("tops up from the wallet", { timeout: 30_000 }, async () => {
    const { dispatch, credits, payment, reach, labels } =
      await start("wallet_connected");
    expect(labels()).toEqual(["Stop renewal", "Renew by card instead"]);
    expect(credits().can.top_up_by).toEqual(["card", "wallet", "invoice"]);
    dispatch({ kind: "top_up", cents: 2500, method: "wallet" });
    await reach("paid");
    expect(paidWords(payment())).toBe("Paid. 25,000 credits added.");
  });

  it("renews from the wallet instead of the card", {
    timeout: 30_000,
  }, async () => {
    const { labels, connect } = await start("signed_in");
    expect(labels()).toEqual(["Stop renewal", "Manage on Stripe"]);
    await connect();
    await until(() =>
      expect(labels()).toEqual([
        "Stop renewal",
        "Manage on Stripe",
        "Renew from wallet instead",
      ]),
    );
  });

  it("renews a given plan from the wallet", { timeout: 30_000 }, async () => {
    const { dispatch, credits, labels, connect } = await start("plan_comped");
    expect(labels()).toEqual(["Add a card"]);
    await connect();
    // The wallet can renew the plan, by the renewal's control.
    await until(() =>
      expect(labels()).toEqual(["Resume renewal", "Add a card"]),
    );
    dispatch({ kind: "set_renewal", renews: true });
    await until(() => expect(credits().plan?.renews_by).toBe("wallet"));
  });

  it("comes back to a lapsed plan from the wallet", {
    timeout: 30_000,
  }, async () => {
    const { labels, connect } = await start("plan_lapsed");
    await connect();
    await until(() =>
      expect(labels()).toEqual(["Pay $50", "Pay $50 from wallet"]),
    );
  });
});
