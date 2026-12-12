// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  CreditsView,
  FakeScenario,
  PaymentView,
} from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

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
    return { ...fake, ...payment, credits, reach, opened };
  }

  it("pays for the plan, then a top-up", { timeout: 30_000 }, async () => {
    const { pay, paidWords, readyHint, dispatch, credits, reach, opened } =
      await start("checkout_paid");
    pay({ kind: "plan_checkout", method: "card" });
    await reach("starting");
    expect(credits().payment?.price).toBeNull();
    await reach("ready");
    expect(opened).toEqual(["https://checkout.invalid/pay/1"]);
    expect(readyHint(credits().payment as PaymentView)).toBe(
      "This updates when the payment is done.",
    );
    await reach("paid");
    const paid = credits().payment as PaymentView;
    expect(paidWords(paid)).toMatch(/^Paid\. The plan is paid until \w+ \d+/);
    dispatch({ kind: "dismiss_payment" });
    await until(() => expect(credits().payment).toBeNull());
    expect(credits().plan?.state).toBe("active");

    pay({ kind: "top_up", cents: 2500, method: "card" });
    await reach("ready");
    expect(opened.at(-1)).toBe("https://checkout.invalid/pay/2");
    await reach("paid");
    const topUp = credits().payment as PaymentView;
    expect(paidWords(topUp)).toBe("Paid. 25,000 credits added.");
  });

  it("says why a payment failed, to try again", {
    timeout: 30_000,
  }, async () => {
    const { pay, retry, credits, reach } = await start("checkout_fails");
    pay({ kind: "plan_checkout", method: "card" });
    await reach("failed");
    const payment = credits().payment as PaymentView;
    expect(payment.state).toMatchObject({
      error: { message: "The payment failed." },
    });
    expect(retry(payment)).toEqual({ kind: "plan_checkout", method: "card" });
  });

  it("says a payment page expired", { timeout: 30_000 }, async () => {
    const { pay, credits, reach } = await start("checkout_expires");
    pay({ kind: "plan_checkout", method: "card" });
    await reach("expired");
    const { ended } = await import("./stripe");
    expect(ended(credits())).toBe(true);
  });

  it("tries a refused top-up again", { timeout: 30_000 }, async () => {
    const { pay, retry, credits, reach } = await start("plan_none");
    pay({ kind: "top_up", cents: 2500, method: "card" });
    await reach("failed");
    const payment = credits().payment as PaymentView;
    expect(retry(payment)).toEqual({
      kind: "top_up",
      cents: 2500,
      method: "card",
    });
  });

  it("opens the portal", { timeout: 30_000 }, async () => {
    const { pay, reach, opened } = await start("signed_in");
    pay({ kind: "open_portal" });
    await reach("ready");
    expect(opened).toEqual(["https://portal.invalid/"]);
  });

  it("saves a card alone, with no price", { timeout: 30_000 }, async () => {
    const { pay, paidWords, readyHint, credits, reach } =
      await start("plan_comped");
    pay({ kind: "plan_checkout", method: "card" });
    await reach("ready");
    const payment = credits().payment as PaymentView;
    expect(payment.price).toBeNull();
    expect(readyHint(payment)).toBe(
      "This updates when your payment method is saved.",
    );
    const paid = { kind: "paid", paid_until: null } as const;
    expect(paidWords({ ...payment, state: paid })).toBe(
      "Payment method saved.",
    );
  });
});
