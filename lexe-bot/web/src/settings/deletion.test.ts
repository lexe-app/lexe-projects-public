import { describe, expect, it } from "vitest";
import type {
  CreditsView,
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

const plan = (change: Partial<PlanView> = {}): PlanView => ({
  name: "lexe.bot",
  state: "active",
  paid_until: DEC_4,
  renews_by: null,
  renewal: null,
  method: "card",
  allowance: null,
  comeback: null,
  standing: {
    kind: "active",
    until: DEC_4,
    renews: true,
    free: false,
    breaks_at: null,
  },
  ...change,
});

const wallet = { kind: "lexe", name: "Lexe" } as WalletView;

/** The credit page's view: no credit, plan or wallet, but as `change` says. */
const credits = (change: Partial<CreditsView> = {}) =>
  ({
    balance_micro: 0,
    balance: "0 credits",
    plan: null,
    wallet: null,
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
    const active = credits({ plan: plan({ renews_by: "card" }) });
    expect(lines([], active)).toEqual([
      CHATS,
      "The rest of your plan, paid until Dec 4. It is not refunded.",
      "Your saved payment method, and the plan's renewal.",
    ]);
    const byWallet = credits({ plan: plan({ renews_by: "wallet" }) });
    expect(lines([], byWallet)).toHaveLength(2);
    const lapsed = credits({ plan: plan({ state: "lapsed" }) });
    expect(lines([], lapsed)).toEqual([CHATS]);
  });

  it("is the connection to a wallet", () => {
    expect(lines([], credits({ wallet }))).toEqual([
      CHATS,
      "lexe.bot's connection to your wallet. Revoke it in your wallet too.",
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
