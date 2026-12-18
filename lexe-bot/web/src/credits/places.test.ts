// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ConnectView,
  CreditsView,
  PaymentView,
} from "../../wasm/lexe_bot_wasm.js";
import { activePlan, creditsView, walletView } from "../test/credits";
import {
  close,
  connectWallet,
  flowPlace,
  followCredits,
  forgetPlaces,
  isOpen,
  paymentIn,
  paymentPlace,
  places,
  setPlanMethod,
  startPayment,
} from "./places.svelte";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
  onAccountGone: () => () => {},
}));
const toasts = vi.hoisted(() => [] as unknown[]);
vi.mock("../ui/toast.svelte", () => ({
  toast: (options: unknown) => toasts.push(options),
}));

const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;

/** Two wallets and the card, the plan's paid by wallet 1. */
function credits(change: Partial<CreditsView> = {}): CreditsView {
  return creditsView(null, {
    plan: activePlan(DEC_4),
    methods: {
      card: { name: "Visa ending in 4242" },
      wallets: [walletView(1), walletView(2, { name: "Coinos" })],
      plan: { kind: "wallet", id: 1 },
      top_up: null,
    },
    ...change,
  });
}

function payment(
  purpose: PaymentView["purpose"],
  state: PaymentView["state"],
): PaymentView {
  return {
    purpose,
    method: "wallet",
    price: "$25",
    months: purpose === "plan" ? 1 : null,
    buys: "25,000 credits",
    sats: null,
    state,
    wallet: "Alby Hub",
  };
}

const paying = (
  purpose: PaymentView["purpose"],
  state: PaymentView["state"] = { kind: "charging" },
) => credits({ payment: payment(purpose, state) });

const flow = (state: ConnectView["state"], replaces: number | null = null) =>
  credits({
    connect: { by: { kind: "lexe" }, state, replaces, wallet: 3 },
  });

const failed = {
  kind: "failed",
  error: { kind: "other", message: "No budget" },
  why: "No budget",
} as const;

describe("where a payment or a flow shows, and what follows it", () => {
  let open: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    forgetPlaces();
    sent.length = 0;
    toasts.length = 0;
    open = vi.spyOn(window, "open").mockImplementation(() => null);
  });

  it("shows a payment where it started, else by what it is for", () => {
    expect(paymentPlace(paying("plan"))).toBe("plan");
    expect(paymentPlace(paying("top_up"))).toBe("extra");
    expect(paymentPlace(paying("card"))).toBe("add");
    expect(paymentPlace(credits())).toBeNull();

    startPayment("retry", { kind: "retry_plan" }, credits());
    expect(sent).toEqual([{ kind: "retry_plan" }]);
    const retrying = paying("plan");
    expect(paymentIn("retry", retrying)).toBe(retrying.payment);
    expect(paymentIn("plan", retrying)).toBeNull();
    expect(isOpen("retry", retrying)).toBe(true);
    expect(isOpen("plan", retrying)).toBe(false);
  });

  it("starts no payment over one the core or a wallet works on", () => {
    for (const kind of ["starting", "charging"] as const) {
      const by = { kind: "wallet", id: 2 } as const;
      startPayment("plan", { kind: "pay_plan", by }, paying("plan", { kind }));
    }
    expect(sent).toEqual([]);
  });

  it("drops one that waits on the user, for the new one", () => {
    const invoice = {
      kind: "invoice",
      invoice: "lnbc1",
      sats: 1,
      expires_at: 0,
    };
    const by = { kind: "card" } as const;
    startPayment(
      "extra",
      { kind: "buy_credits", cents: 2500, by },
      paying("top_up", invoice as PaymentView["state"]),
    );
    expect(sent).toEqual([
      { kind: "dismiss_payment" },
      { kind: "buy_credits", cents: 2500, by },
    ]);
    // On the click, a blank tab for Stripe's page.
    expect(open).toHaveBeenCalledWith("about:blank", "_blank");
  });

  it("says a payment paid, once, and closes its chooser", () => {
    places.open.add("extra");
    places.dollars = "30";
    const by = { kind: "wallet", id: 1 } as const;
    startPayment("extra", { kind: "buy_credits", cents: 3000, by }, credits());
    const paid = paying("top_up", { kind: "paid", paid_until: null });
    followCredits(paid);
    // The core shows it until it reads the dismissal.
    followCredits(paid);
    expect(toasts).toEqual([
      { message: "Paid. 25,000 credits were added.", tone: "success" },
    ]);
    expect(sent.slice(1)).toEqual([{ kind: "dismiss_payment" }]);
    expect(isOpen("extra", paid)).toBe(false);
    expect(places.dollars).toBeNull();
  });

  it('puts a failed "Retry now" in the plan\'s card, and else keeps it', () => {
    startPayment("retry", { kind: "retry_plan" }, credits());
    const refused = paying("plan", failed);
    followCredits(refused);
    expect(places.tried).toBe(true);
    expect(sent.at(-1)).toEqual({ kind: "dismiss_payment" });
    expect(paymentIn("retry", refused)).toBeNull();
    expect(toasts).toEqual([]);

    // Started from the plan's chooser, it says why there, until closed.
    followCredits(credits());
    sent.length = 0;
    const by = { kind: "wallet", id: 1 } as const;
    startPayment("plan", { kind: "pay_plan", by }, credits());
    followCredits(refused);
    expect(sent).toEqual([{ kind: "pay_plan", by }]);
    expect(paymentIn("plan", refused)).toBe(refused.payment);
    // "Retry now" again forgets the last try.
    startPayment("retry", { kind: "retry_plan" }, credits());
    expect(places.tried).toBe(false);
  });

  it("says the plan's method changed once it holds, else keeps its chooser", () => {
    places.open.add("plan");
    setPlanMethod({ kind: "wallet", id: 2 });
    expect(sent).toEqual([
      { kind: "set_plan_method", by: { kind: "wallet", id: 2 } },
    ]);
    // Not yet under way, then under way, then done.
    followCredits(credits());
    followCredits(credits({ changing: { kind: "plan_method" } }));
    expect(toasts).toEqual([]);
    const moved = credits({
      methods: { ...credits().methods, plan: { kind: "wallet", id: 2 } },
    });
    followCredits(moved);
    expect(toasts).toEqual([
      { message: "Payment method changed", tone: "success" },
    ]);
    expect(places.open.has("plan")).toBe(false);

    // Refused, it stays as it was: the core's error says why.
    places.open.add("plan");
    setPlanMethod({ kind: "card" });
    followCredits(credits({ changing: { kind: "plan_method" } }));
    followCredits(credits());
    expect(toasts).toHaveLength(1);
    expect(places.open.has("plan")).toBe(true);
  });

  it("picks a wallet connected from a chooser", () => {
    connectWallet("plan", { kind: "lexe" });
    expect(sent).toEqual([
      { kind: "connect_wallet", how: { kind: "lexe" }, replaces: null },
    ]);
    expect(flowPlace(flow({ kind: "starting" }))).toBe("plan");
    expect(isOpen("plan", flow({ kind: "starting" }))).toBe(true);

    const connected = flow({ kind: "connected" });
    followCredits(connected);
    followCredits(connected);
    expect(places.picks.get("plan")).toBe("wallet:3");
    expect(sent.slice(1)).toEqual([{ kind: "dismiss_connect" }]);
    expect(flowPlace(connected)).toBeNull();
  });

  it("closes the way to add one once its wallet connects", () => {
    places.open.add("add");
    connectWallet("add", { kind: "lexe" });
    followCredits(flow({ kind: "connected" }));
    expect(places.open.has("add")).toBe(false);
    expect(places.picks.size).toBe(0);
  });

  it("opens a wallet's page in the click's tab", () => {
    connectWallet("add", { kind: "nwc", wallet: "coinos" });
    expect(open).toHaveBeenCalledWith("about:blank", "_blank");
    open.mockClear();
    connectWallet("add", { kind: "nwc", wallet: "alby_go" });
    expect(open).not.toHaveBeenCalled();
  });

  it('shows a flow by the wallet it connects again, else by "Add"', () => {
    expect(flowPlace(flow({ kind: "starting" }, 2))).toBe("wallet:2");
    expect(flowPlace(flow({ kind: "starting" }))).toBe("add");
  });

  it("closes a chooser with what shows in it", () => {
    places.open.add("extra");
    places.dollars = "30";
    close("extra", paying("top_up", { kind: "ready", url: "", expires_at: 0 }));
    expect(places.open.has("extra")).toBe(false);
    expect(places.dollars).toBeNull();
    expect(sent).toEqual([{ kind: "dismiss_payment" }]);

    connectWallet("plan", { kind: "lexe" });
    sent.length = 0;
    close("plan", flow({ kind: "starting" }));
    expect(sent).toEqual([{ kind: "dismiss_connect" }]);
  });
});
