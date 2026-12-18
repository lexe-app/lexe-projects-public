// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  CreditsView,
  FakeScenario,
  PaymentView,
} from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import type { PayIntent } from "./payment";

describe("paying on Stripe's page, on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 10 });

  /**
   * The fake, with what the page would do: a click's blank tab, which
   * records the URL it is pointed at, as the credit page points it.
   */
  async function start(scenario: FakeScenario) {
    const opened: string[] = [];
    const tab = { opener: null, closed: false, location: { href: "" } };
    Object.defineProperty(tab.location, "href", {
      set: (url: string) => opened.push(url),
    });
    vi.spyOn(window, "open").mockImplementation(() => tab as unknown as Window);
    const fake = await startFake(scenario);
    const payment = await import("./payment");
    const stripe = await import("./stripe");
    const credits = () => fake.views.credits as CreditsView;
    await until(() => expect(credits()).not.toBeNull());
    /** Waits for `kind`, pointing the tab at a page that's ready. */
    const reach = async (kind: string) => {
      await until(() => {
        const url = stripe.stripeUrl(credits());
        if (url) payment.stripeTab.go(url);
        const state = credits().payment?.state.kind ?? credits().portal?.kind;
        expect(state).toBe(kind);
      });
    };
    /** Asks for `intent` as the page does, with the click's tab. */
    const pay = (intent: PayIntent) => payment.pay(intent, credits());
    return { ...fake, ...payment, pay, credits, reach, opened };
  }

  const card = { kind: "card" } as const;

  it("pays for the plan, then extra credits", { timeout: 30_000 }, async () => {
    const { pay, paidWords, dispatch, credits, reach, opened } =
      await start("checkout_paid");
    pay({ kind: "pay_plan", by: card });
    await reach("starting");
    expect(credits().payment?.price).toBeNull();
    await reach("ready");
    expect(opened).toEqual(["https://checkout.invalid/pay/1"]);
    await reach("paid");
    const paid = credits().payment as PaymentView;
    expect(paidWords(paid)).toMatch(/^Paid\. The plan is paid until \w+ \d+/);
    dispatch({ kind: "dismiss_payment" });
    await until(() => expect(credits().payment).toBeNull());
    expect(credits().plan?.standing.kind).toBe("active");

    pay({ kind: "buy_credits", cents: 2500, by: card });
    await reach("ready");
    expect(opened.at(-1)).toBe("https://checkout.invalid/pay/2");
    await reach("paid");
    const extra = credits().payment as PaymentView;
    expect(paidWords(extra)).toBe("Paid. 25,000 credits were added.");
  });

  it("says a payment failed, with no reason the server didn't give", {
    timeout: 30_000,
  }, async () => {
    const { pay, failureWords, credits, reach } = await start("checkout_fails");
    pay({ kind: "pay_plan", by: card });
    await reach("failed");
    const payment = credits().payment as PaymentView;
    expect(payment.state).toMatchObject({
      error: { message: "The payment failed." },
      why: null,
    });
    expect(failureWords(payment)).toEqual({
      heading: "Your $25 card payment didn't go through.",
      lines: [],
    });
  });

  it("says a payment page expired", { timeout: 30_000 }, async () => {
    const { pay, credits, reach } = await start("checkout_expires");
    pay({ kind: "pay_plan", by: card });
    await reach("expired");
    const { ended } = await import("./stripe");
    expect(ended(credits())).toBe(true);
  });

  it("refuses extra credits without a plan", { timeout: 30_000 }, async () => {
    const { pay, reach } = await start("plan_none");
    pay({ kind: "buy_credits", cents: 2500, by: card });
    await reach("failed");
  });

  it("opens the portal", { timeout: 30_000 }, async () => {
    const { pay, reach, opened } = await start("signed_in");
    pay({ kind: "open_portal" });
    await reach("ready");
    expect(opened).toEqual(["https://portal.invalid/"]);
  });

  it("saves a card alone, with no price", { timeout: 30_000 }, async () => {
    const { pay, paidWords, credits, reach } = await start("plan_comped");
    pay({ kind: "add_card" });
    await reach("ready");
    const payment = credits().payment as PaymentView;
    expect(payment).toMatchObject({ purpose: "card", price: null });
    const paid = { kind: "paid", paid_until: null } as const;
    expect(paidWords({ ...payment, state: paid })).toBe(
      "Your payment method is saved.",
    );
  });

  it("saves a card for the plan on Stripe's page, with none saved", {
    timeout: 30_000,
  }, async () => {
    const { pay, credits, reach, opensStripe } = await start("plan_comped");
    const intent = { kind: "set_plan_method", by: card } as const;
    expect(opensStripe(intent, credits())).toBe(true);
    pay(intent);
    await reach("ready");
    expect(credits().payment?.purpose).toBe("card");
  });
});
