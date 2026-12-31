import { describe, expect, it } from "vitest";
import type {
  CreditsView,
  MethodsView,
  PlanView,
  WalletView,
} from "../../wasm/lexe_bot_wasm.js";
import {
  activePlan,
  creditsView,
  duePlan,
  planView,
  VISA,
  walletView,
} from "../test/credits";
import {
  type Choice,
  cantPay,
  choiceOf,
  chooserRows,
  disconnectConfirm,
  extraLabel,
  firstRow,
  methodOf,
  methodsOf,
  noMethodsLine,
  payLabel,
  payWith,
  planPayer,
  renews,
  useLabel,
  uses,
} from "./methods";

const now = Date.UTC(2026, 10, 14, 12);
const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;

/** Alby Hub for the plan, Coinos for extra credits, and the Visa. */
function methods(change: Partial<MethodsView> = {}): MethodsView {
  return {
    card: VISA,
    wallets: [walletView(1), walletView(2, { name: "Coinos" })],
    plan: { kind: "wallet", id: 1 },
    top_up: { kind: "wallet", id: 2 },
    ...change,
  };
}

function credits(
  plan: PlanView | null = activePlan(DEC_4),
  change: Partial<CreditsView> = {},
): CreditsView {
  return creditsView(null, {
    plan,
    methods: methods(),
    can: { ...creditsView(null).can, connect_wallet: true, add_card: false },
    ...change,
  });
}

describe("the methods", () => {
  it("lists the wallets, oldest first, then the card", () => {
    expect(methodsOf(credits()).map((m) => [m.key, m.name])).toEqual([
      ["wallet:1", "Alby Hub"],
      ["wallet:2", "Coinos"],
      ["card", "Visa ending in 4242"],
    ]);
    const none = methods({ card: null, wallets: [] });
    expect(methodsOf(credits(null, { methods: none }))).toEqual([]);
  });

  it("says what each pays for", () => {
    const [alby, coinos, card] = methodsOf(credits());
    expect(uses(credits(), alby)).toEqual(["Plan"]);
    expect(uses(credits(), coinos)).toEqual(["Credit purchases"]);
    expect(uses(credits(), card)).toEqual([]);
    const both = methods({ plan: { kind: "card" }, top_up: { kind: "card" } });
    expect(uses(credits(null, { methods: both }), card)).toEqual([
      "Plan",
      "Credit purchases",
    ]);
  });

  it("finds the plan's, while it can pay", () => {
    expect(planPayer(credits())?.name).toBe("Alby Hub");
    expect(methodOf(credits(), { kind: "card" })?.name).toBe(
      "Visa ending in 4242",
    );
    // Gone, or unable to pay.
    expect(methodOf(credits(), { kind: "wallet", id: 9 })).toBeNull();
    const revoked = methods({
      wallets: [walletView(1, { pays: false, standing: { kind: "expired" } })],
    });
    expect(planPayer(credits(activePlan(DEC_4), { methods: revoked }))).toBe(
      null,
    );
  });

  it("renews while its switch is on, or it's due, and its method can pay", () => {
    expect(renews(credits())).toBe(true);
    expect(renews(credits(activePlan(DEC_4, { renews: false })))).toBe(false);
    expect(renews(credits(duePlan(DEC_4)))).toBe(true);
    const none = methods({ plan: null });
    expect(renews(credits(activePlan(DEC_4), { methods: none }))).toBe(false);
    expect(renews(credits(null))).toBe(false);
  });

  it("says why a wallet can't pay, short", () => {
    const off = (standing: WalletView["standing"]) =>
      cantPay(walletView(1, { pays: false, standing }));
    expect(off({ kind: "revoked", why: "Gone" })).toBe(
      "The connection was revoked",
    );
    expect(off({ kind: "expired" })).toBe("The connection has ended");
    expect(off({ kind: "read_only" })).toBe(
      "Read only: staging can't charge a Lexe wallet",
    );
    // A standing this version doesn't know says nothing.
    expect(off({ kind: "unknown" })).toBeNull();
    expect(cantPay(walletView(1))).toBeNull();
  });

  it("says none yet, and when one may be added", () => {
    const none = (plan: PlanView | null) => noMethodsLine(credits(plan));
    expect(none(activePlan(DEC_4))).toBe("None yet.");
    expect(none(duePlan(DEC_4))).toBe("None yet.");
    expect(none(null)).toBe(
      "None yet. You can add a payment method now, or when you start the plan.",
    );
    expect(none(planView({ kind: "broken", on: DEC_4 }))).toBe(
      "None yet. You can add a payment method now, or when you start the plan.",
    );
    const comeback = { months: 1, price: "$25", paid_until: 0, breaks_at: 0 };
    const ended = planView({ kind: "ended", on: DEC_4, free: false, comeback });
    expect(none(ended)).toBe(
      "None yet. You can add a payment method now, or when you restart the " +
        "plan.",
    );
  });

  it("asks before disconnecting, saying if the plan then ends", () => {
    const [alby, coinos] = methodsOf(credits());
    expect(disconnectConfirm(credits(), alby, now)).toEqual({
      title: "Disconnect Alby Hub?",
      body:
        "The plan renews with Alby Hub, so disconnecting ends the plan on " +
        "Dec 4 unless you choose another payment method. Revoke the " +
        "connection in your wallet too.",
    });
    expect(disconnectConfirm(credits(), coinos, now)).toEqual({
      title: "Disconnect Coinos?",
      body: "Revoke the connection in your wallet too.",
    });
    // Its months are over, so the plan ends at once.
    const due = credits(duePlan(DEC_4));
    expect(disconnectConfirm(due, alby, now).body).toMatch(
      /^The plan renews with Alby Hub, so disconnecting ends the plan at once unless/,
    );
    // Renewal off: nothing ends that wouldn't.
    const off = credits(activePlan(DEC_4, { renews: false }));
    expect(disconnectConfirm(off, alby, now).body).toBe(
      "Revoke the connection in your wallet too.",
    );
  });
});

describe("a chooser", () => {
  it("lists the methods, then a wallet to connect", () => {
    expect(chooserRows(credits(), {})).toEqual([
      {
        key: "wallet:1",
        icon: "wallet",
        name: "Alby Hub",
        line: "Bitcoin wallet",
        off: false,
      },
      {
        key: "wallet:2",
        icon: "wallet",
        name: "Coinos",
        line: "Bitcoin wallet",
        off: false,
      },
      {
        key: "card",
        icon: "card",
        name: "Visa ending in 4242",
        line: "Card, through Stripe",
        off: false,
      },
      {
        key: "connect",
        icon: "wallet",
        name: "Connect a wallet",
        line: "Lexe, Alby Hub, Coinos and others",
        off: false,
      },
    ]);
  });

  it("offers a card to add while none is saved, and an invoice", () => {
    const can = { ...credits().can, add_card: true, invoice: true };
    const rows = chooserRows(credits(null, { can }), { invoice: true });
    expect(rows.slice(-3)).toEqual([
      {
        key: "new_card",
        icon: "card",
        name: "Add a card",
        line: "On Stripe's page",
        off: false,
      },
      expect.objectContaining({ key: "connect" }),
      {
        key: "invoice",
        icon: "zap",
        name: "Pay an invoice",
        line: "Once, from any Lightning wallet",
        off: false,
      },
    ]);
    // Only what the chooser asks for, as the offer takes it.
    expect(chooserRows(credits(null, { can }), {}).at(-1)?.key).toBe("connect");
    const none = { ...can, connect_wallet: false, invoice: false };
    expect(
      chooserRows(credits(null, { can: none }), { invoice: true }).at(-1)?.key,
    ).toBe("new_card");
  });

  it("lists only what may be added, for adding one", () => {
    const can = { ...credits().can, add_card: true };
    const keys = chooserRows(credits(null, { can }), { only: "new" }).map(
      (row) => row.key,
    );
    expect(keys).toEqual(["new_card", "connect"]);
    const off = { ...can, add_card: false, connect_wallet: false };
    expect(chooserRows(credits(null, { can: off }), { only: "new" })).toEqual(
      [],
    );
  });

  it("says why a wallet can't pay in its line, and can't pick it", () => {
    const expired = methods({
      wallets: [walletView(1, { pays: false, standing: { kind: "expired" } })],
    });
    const [row] = chooserRows(credits(null, { methods: expired }), {});
    expect(row).toMatchObject({ line: "The connection has ended", off: true });
  });

  it("starts on the method picked for its purpose, else the first", () => {
    const rows = chooserRows(credits(), {});
    expect(firstRow(rows, { kind: "wallet", id: 2 })).toBe("wallet:2");
    expect(firstRow(rows, null)).toBe("wallet:1");
    // One that can't pay isn't picked.
    const expired = methods({
      wallets: [walletView(1, { pays: false }), walletView(2)],
    });
    const off = chooserRows(credits(null, { methods: expired }), {});
    expect(firstRow(off, { kind: "wallet", id: 1 })).toBe("wallet:2");
    expect(firstRow([], null)).toBeNull();
  });

  it("chooses what its row names, and pays with it", () => {
    const view = credits();
    const alby = choiceOf(view, "wallet:1");
    expect(alby && payWith(alby)).toEqual({ kind: "wallet", id: 1 });
    const card = choiceOf(view, "card");
    expect(card && payWith(card)).toEqual({ kind: "card" });
    expect(payWith({ kind: "new_card" })).toEqual({ kind: "card" });
    expect(payWith({ kind: "invoice" })).toEqual({ kind: "invoice" });
    expect(choiceOf(view, "connect")).toBeNull();
    expect(choiceOf(view, "wallet:9")).toBeNull();
  });

  it("names its button by what pays, and how", () => {
    const view = credits();
    const alby = choiceOf(view, "wallet:1") as Choice;
    const card = choiceOf(view, "card") as Choice;
    const newCard: Choice = { kind: "new_card" };
    expect(payLabel(alby, "$25")).toBe("Pay $25 with Alby Hub");
    expect(payLabel(card, "$25")).toBe("Continue to Stripe");
    expect(payLabel(newCard, "$25")).toBe("Continue to Stripe");
    expect(useLabel(alby)).toBe("Use Alby Hub");
    expect(useLabel(card)).toBe("Use Visa ending in 4242");
    expect(useLabel(newCard)).toBe("Continue to Stripe");
    expect(extraLabel(alby, "$25")).toBe("Pay $25 with Alby Hub");
    expect(extraLabel(alby, null)).toBe("Pay with Alby Hub");
    expect(extraLabel(card, "$25")).toBe("Continue to Stripe");
    expect(extraLabel(newCard, "$25")).toBe("Continue to Stripe");
    expect(extraLabel({ kind: "invoice" }, "$25")).toBe("Show the invoice");
  });
});
