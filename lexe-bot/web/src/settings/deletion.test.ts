import { describe, expect, it } from "vitest";
import type {
  CreditsView,
  DueView,
  HomeView,
  PlanView,
  WalletView,
} from "../../wasm/lexe_bot_wasm.js";
import { deletedLines, deletingLine } from "./deletion";

const NOW = Date.UTC(2026, 10, 15, 12);
const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
const CHATS = "Your chats and routines, on every device.";
const CLOUD = "Your cloud computer and every file on it.";
const MACHINES =
  "lexe.bot on your own computers stops working. Their files stay.";

const home = (
  kind: HomeView["kind"],
  state: HomeView["state"] = { kind: "asleep" },
) => ({ id: kind, kind, name: kind, selected: false, state }) as HomeView;

const plan = (standing: PlanView["standing"]): PlanView => ({
  name: "lexe.bot",
  state: "active",
  paid_until: DEC_4,
  renews_by: null,
  renewal: null,
  method: "card",
  allowance: null,
  comeback: null,
  standing,
});

/** A plan paid until Dec 4, whose switch is `renews`. */
const active = (renews = true) =>
  plan({ kind: "active", until: DEC_4, renews, free: false, breaks_at: null });

const wallet = (id: number) =>
  ({ id, kind: "lexe", name: "Lexe", pays: true }) as WalletView;

/**
 * The credit page's view: no credit, plan, card or wallet, but as `change`
 * says.
 */
const credits = (change: Partial<CreditsView> = {}) =>
  ({
    balance_micro: 0,
    balance: "0 credits",
    plan: null,
    wallet: null,
    methods: { card: null, wallets: [], plan: null, top_up: null },
    ...change,
  }) as CreditsView;

const lines = (homes: HomeView[], view: CreditsView | null) =>
  deletedLines(homes, view, NOW);

describe("what deleting the account deletes", () => {
  it("is always the chats and routines", () => {
    expect(lines([], null)).toEqual([CHATS]);
    expect(lines([], credits())).toEqual([CHATS]);
  });

  it("is the cloud computer, unless it has none", () => {
    expect(lines([home("cloud")], null)).toEqual([CHATS, CLOUD]);
    const deleted = { kind: "no_computer" } as HomeView["state"];
    expect(lines([home("cloud", deleted)], null)).toEqual([CHATS]);
  });

  it("stops lexe.bot on the machines, in one line for all", () => {
    const homes = [home("cloud"), home("machine"), home("machine")];
    expect(lines(homes, null)).toEqual([CHATS, CLOUD, MACHINES]);
  });

  it("is the credit, as its page says it, while above zero", () => {
    const some = credits({ balance_micro: 1, balance: "12,345 credits" });
    expect(lines([], some)).toEqual([
      CHATS,
      "Your balance of 12,345 credits. It is not refunded.",
    ]);
    const owed = credits({ balance_micro: -420_000, balance: "-42 credits" });
    expect(lines([], owed)).toEqual([CHATS]);
  });

  it("is the rest of an active plan, and its renewal by card", () => {
    const card = { name: "Visa ending in 4242" };
    const byCard = credits({
      plan: active(),
      methods: { card, wallets: [], plan: { kind: "card" }, top_up: null },
    });
    expect(lines([], byCard)).toEqual([
      CHATS,
      "The rest of your plan, paid until Dec 4. It is not refunded.",
      "Your saved payment method, and the plan's renewal.",
    ]);
    // A card that renews nothing, as renewal is off, is saved all the same.
    const off = credits({ ...byCard, plan: active(false) });
    expect(lines([], off)).toEqual([
      CHATS,
      "The rest of your plan, paid until Dec 4. It is not refunded.",
      "Your saved payment method.",
    ]);
    const byWallet = credits({
      plan: active(),
      methods: {
        card: null,
        wallets: [wallet(1)],
        plan: { kind: "wallet", id: 1 },
        top_up: null,
      },
    });
    expect(lines([], byWallet)).toHaveLength(3);
    const ended = credits({
      plan: plan({
        kind: "ended",
        on: DEC_4,
        free: false,
        comeback: { months: 1, price: "$25", paid_until: 0, breaks_at: 0 },
      }),
    });
    expect(lines([], ended)).toEqual([CHATS]);
    const due = credits({
      plan: plan({ kind: "due", due: {} as DueView }),
    });
    expect(lines([], due)).toEqual([CHATS]);
  });

  it("is the connection to each wallet", () => {
    const one = { card: null, wallets: [wallet(1)], plan: null, top_up: null };
    expect(lines([], credits({ methods: one }))).toEqual([
      CHATS,
      "lexe.bot's connection to your wallet. Revoke it in your wallet too.",
    ]);
    const two = { ...one, wallets: [wallet(1), wallet(2)] };
    expect(lines([], credits({ methods: two }))).toEqual([
      CHATS,
      "lexe.bot's connections to your wallets. Revoke them in your wallets " +
        "too.",
    ]);
  });
});

describe("a deletion under way", () => {
  it("says it checks the password, then deletes", () => {
    expect(deletingLine({ kind: "stretching" })).toBe(
      "Checking your password…",
    );
    expect(deletingLine({ kind: "deleting" })).toBe("Deleting your account…");
    const error = { kind: "bad_login", message: "Wrong password" } as const;
    expect(deletingLine({ kind: "refused", error })).toBeNull();
    expect(deletingLine(null)).toBeNull();
  });
});
