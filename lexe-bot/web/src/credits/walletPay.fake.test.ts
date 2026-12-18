// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  CreditsView,
  FakeScenario,
  PaymentView,
} from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { methodsOf, planPayer } from "./methods";
import {
  chargingLines,
  expiredLine,
  failureWords,
  invoiceAmount,
  paidWords,
  timeLeft,
} from "./payment";
import { headline } from "./plan";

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
    /** Connects Lexe's wallet, as its app approves 3 s on: its id. */
    const connect = async () => {
      const how = { kind: "lexe" } as const;
      fake.dispatch({ kind: "connect_wallet", how, replaces: null });
      await until(() => expect(credits().connect?.wallet).toBeTypeOf("number"));
      return credits().connect?.wallet as number;
    };
    return { ...fake, credits, payment, reach, connect };
  }

  it("charges a wallet for the plan", { timeout: 30_000 }, async () => {
    const { dispatch, credits, payment, reach, connect } =
      await start("wallet_charge_slow");
    const id = await connect();
    dispatch({ kind: "pay_plan", by: { kind: "wallet", id } });
    await reach("charging");
    expect(chargingLines(payment())[0]).toBe("Charging your wallet…");
    await reach("paid");
    expect(paidWords(payment())).toMatch(/^Paid\. The plan is paid until /);
    dispatch({ kind: "dismiss_payment" });
    await until(() => expect(planPayer(credits())?.wallet?.id).toBe(id));
    expect(headline(credits())).toMatch(/^Renews on \w+ \d+/);
  });

  it("says why a wallet refused, by its name", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, credits, payment, reach, connect } = await start(
      "wallet_charge_fails",
    );
    // A second Lexe wallet, named apart from the first.
    const id = await connect();
    const name = credits().methods.wallets.find((w) => w.id === id)?.name;
    expect(name).toBe("Lexe 2");
    dispatch({ kind: "pay_plan", by: { kind: "wallet", id } });
    await reach("charging");
    await reach("failed");
    const { heading, lines } = failureWords(payment());
    expect(heading).toBe("Your $25 payment from Lexe 2 didn't go through.");
    expect(lines).toEqual([expect.stringMatching(/^Reason: ./)]);
  });

  it("shows an invoice, then its payment", { timeout: 30_000 }, async () => {
    const { dispatch, credits, payment, reach } = await start("invoice_paid");
    expect(credits().can.invoice).toBe(true);
    const by = { kind: "invoice" } as const;
    dispatch({ kind: "buy_credits", cents: 2500, by });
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
    expect(paidWords(payment())).toBe("Paid. 25,000 credits were added.");
    dispatch({ kind: "dismiss_payment" });
  });

  it("says an invoice expired", { timeout: 30_000 }, async () => {
    const { dispatch, payment, reach } = await start("invoice_expires");
    const by = { kind: "invoice" } as const;
    dispatch({ kind: "buy_credits", cents: 2500, by });
    await reach("invoice");
    await reach("expired");
    expect(expiredLine(payment())).toBe("This invoice expired unpaid.");
  });

  it("buys extra credits from a wallet", { timeout: 30_000 }, async () => {
    const { dispatch, credits, payment, reach } = await start("methods");
    const coinos = methodsOf(credits()).find((m) => m.name === "Coinos");
    dispatch({ kind: "buy_credits", cents: 2500, by: coinos!.by });
    await reach("paid");
    expect(paidWords(payment())).toBe("Paid. 25,000 credits were added.");
  });

  it("makes a wallet connected the plan's, which renews a given plan", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, credits, connect } = await start("plan_comped");
    expect(planPayer(credits())).toBeNull();
    const id = await connect();
    dispatch({ kind: "set_plan_method", by: { kind: "wallet", id } });
    await until(() =>
      expect(credits().changing).toEqual({ kind: "plan_method" }),
    );
    await until(() => expect(credits().changing).toBeNull());
    expect(planPayer(credits())?.wallet?.id).toBe(id);
    const standing = credits().plan?.standing;
    expect(standing?.kind === "active" && standing.renews).toBe(true);
  });

  it("restarts a lapsed plan from a wallet, for what it owes", {
    timeout: 30_000,
  }, async () => {
    const { credits } = await start("plan_lapsed");
    const standing = credits().plan?.standing;
    if (standing?.kind !== "ended") throw new Error(standing?.kind);
    expect(standing.comeback).toMatchObject({ months: 2, price: "$50" });
  });
});
