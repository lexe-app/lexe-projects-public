/**
 * The account's payment methods: its card and wallets, which of them pays
 * for the plan and which for saved credits, and the chooser that picks one,
 * as the Payment methods panel and each chooser say them.
 */

import type {
  CreditsView,
  PaymentView,
  PayWith,
  WalletView,
} from "../../wasm/lexe_bot_wasm.js";
import { dayOnOneLine } from "../lib/format";

/** A card or a wallet, as a list or a chooser shows it. */
export interface Method {
  /** Its row's key: `card`, or `wallet:` and the wallet's id. */
  key: string;
  /** What names it in an intent. */
  by: Extract<PayWith, { kind: "card" | "wallet" }>;
  name: string;
  /** The connected wallet it is; null for the card. */
  wallet: WalletView | null;
  /** It can be charged. */
  pays: boolean;
}

/** What a chooser's main button acts on. */
export type Choice =
  | { kind: "method"; method: Method }
  | { kind: "new_card" }
  | { kind: "invoice" };

/** A row of a chooser: a method, or a way to add one, or to pay once. */
export interface ChooserRow {
  /** A method's key, or `new_card`, `connect` or `invoice`. */
  key: string;
  icon: "card" | "wallet" | "zap";
  name: string;
  /** What it is, or, for a method that can't pay, why not. */
  line: string;
  /** It can't be picked, as `line` says. */
  off: boolean;
}

/** The key of what `by` names: `card`, `wallet:3` or `invoice`. */
export function keyOf(by: PayWith): string {
  return by.kind === "wallet" ? `wallet:${by.id}` : by.kind;
}

/** The account's methods, wallets first, oldest first, then the card. */
export function methodsOf({ methods }: CreditsView): Method[] {
  const wallets = methods.wallets.map(
    (wallet): Method => ({
      key: `wallet:${wallet.id}`,
      by: { kind: "wallet", id: wallet.id },
      name: wallet.name,
      wallet,
      pays: wallet.pays,
    }),
  );
  const card = methods.card && {
    key: "card",
    by: { kind: "card" } as const,
    name: methods.card.name,
    wallet: null,
    pays: true,
  };
  return card ? [...wallets, card] : wallets;
}

/** The method `by` names, if the account has it. */
export function methodOf(
  credits: CreditsView,
  by: PayWith | null,
): Method | null {
  const key = by && keyOf(by);
  return methodsOf(credits).find((method) => method.key === key) ?? null;
}

/** The method picked for the plan, if it can pay. */
export function planPayer(credits: CreditsView): Method | null {
  const method = methodOf(credits, credits.methods.plan);
  return method?.pays ? method : null;
}

/** What `method` pays for: `Plan`, `Credit purchases`, both or neither. */
export function uses({ methods }: CreditsView, method: Method): string[] {
  const picks: [PayWith | null, string][] = [
    [methods.plan, "Plan"],
    [methods.top_up, "Credit purchases"],
  ];
  return picks
    .filter(([by]) => by && keyOf(by) === method.key)
    .map(([, use]) => use);
}

/**
 * Why a wallet can't pay, short, or null if it can, or if its standing is
 * one this version doesn't know.
 */
export function cantPay(wallet: WalletView): string | null {
  if (wallet.pays) return null;
  switch (wallet.standing.kind) {
    case "revoked":
      return "The connection was revoked";
    case "expired":
      return "The connection has ended";
    case "read_only":
      return "Read only: staging can't charge a Lexe wallet";
    default:
      return null;
  }
}

/** What the methods' list says with none; it may wait for the plan. */
export function noMethodsLine({ plan }: CreditsView): string {
  switch (plan?.standing.kind) {
    case "active":
    case "due":
    case "unknown":
      return "None yet.";
    case "ended":
      return (
        "None yet. You can add a payment method now, or when you restart " +
        "the plan."
      );
    default:
      return (
        "None yet. You can add a payment method now, or when you start the " +
        "plan."
      );
  }
}

/**
 * The rows of a chooser: each method, then a card to add, if the offer
 * takes one and none is saved, a wallet to connect, if it takes wallets,
 * and with `invoice` an invoice, if it takes one. With `only` `new`, only
 * what may be added.
 */
export function chooserRows(
  credits: CreditsView,
  {
    only = "all",
    invoice = false,
  }: { only?: "all" | "new"; invoice?: boolean },
): ChooserRow[] {
  const { can } = credits;
  const methods = only === "all" ? methodsOf(credits) : [];
  const rows = methods.map((method): ChooserRow => {
    const why = method.wallet && cantPay(method.wallet);
    return {
      key: method.key,
      icon: method.wallet ? "wallet" : "card",
      name: method.name,
      line: why ?? (method.wallet ? "Bitcoin wallet" : "Card, through Stripe"),
      off: !method.pays,
    };
  });
  if (can.add_card) {
    rows.push({
      key: "new_card",
      icon: "card",
      name: "Add a card",
      line: "On Stripe's page",
      off: false,
    });
  }
  if (can.connect_wallet) {
    rows.push({
      key: "connect",
      icon: "wallet",
      name: "Connect a wallet",
      line: "Lexe, Alby Hub, Coinos and others",
      off: false,
    });
  }
  if (invoice && can.invoice) {
    rows.push({
      key: "invoice",
      icon: "zap",
      name: "Pay an invoice",
      line: "Once, from any Lightning wallet",
      off: false,
    });
  }
  return rows;
}

/**
 * The row a chooser starts on: the one picked for its purpose before, if it
 * can pay, else the first that can; null if none can.
 */
export function firstRow(
  rows: ChooserRow[],
  picked: PayWith | null,
): string | null {
  const open = rows.filter((row) => !row.off);
  const key = picked && keyOf(picked);
  return (open.find((row) => row.key === key) ?? open[0])?.key ?? null;
}

/**
 * The row of what `payment` pays with, if a chooser has it: the card, saved
 * or not, the wallet of its name, or the invoice.
 */
export function paymentKey(
  credits: CreditsView,
  { method, wallet }: PaymentView,
): string | null {
  switch (method) {
    case "card":
      return credits.methods.card ? "card" : "new_card";
    case "invoice":
      return "invoice";
    default:
      return (
        methodsOf(credits).find((m) => m.wallet && m.name === wallet)?.key ??
        null
      );
  }
}

/** What row `key` chooses, if it chooses anything. */
export function choiceOf(credits: CreditsView, key: string): Choice | null {
  if (key === "new_card") return { kind: "new_card" };
  if (key === "invoice") return { kind: "invoice" };
  const method = methodsOf(credits).find((m) => m.key === key);
  return method ? { kind: "method", method } : null;
}

/** What `choice` pays with. */
export function payWith(choice: Choice): PayWith {
  switch (choice.kind) {
    case "method":
      return choice.method.by;
    case "new_card":
      return { kind: "card" };
    case "invoice":
      return { kind: "invoice" };
  }
}

/** Whether `choice` pays on Stripe's page: the card, saved or not. */
export function onStripe(choice: Choice): boolean {
  return payWith(choice).kind === "card";
}

/**
 * A payment's button for `choice`, of `price`: a wallet pays at once, and
 * the card on Stripe's page.
 */
export function payLabel(choice: Choice, price: string): string {
  return choice.kind === "method" && choice.method.wallet
    ? `Pay ${price} with ${choice.method.name}`
    : "Continue to Stripe";
}

/** The plan's method's button, while nothing is due: it charges nothing. */
export function useLabel(choice: Choice): string {
  return choice.kind === "method"
    ? `Use ${choice.method.name}`
    : "Continue to Stripe";
}

/**
 * Saved credits' button for `choice`, of `price` once the amount is
 * allowed: an invoice shows, the card goes through Stripe's page, and a
 * wallet pays at once.
 */
export function extraLabel(choice: Choice, price: string | null): string {
  if (choice.kind === "invoice") return "Show the invoice";
  if (choice.kind === "new_card" || !choice.method.wallet) {
    return "Continue to Stripe";
  }
  const name = choice.method.name;
  return price ? `Pay ${price} with ${name}` : `Pay with ${name}`;
}

/**
 * What disconnecting `method` asks first: whether the plan then ends, as it
 * renews with it, on its end or at once, if its months are over.
 */
export function disconnectConfirm(
  credits: CreditsView,
  method: Method,
  now = Date.now(),
): { title: string; body: string } {
  const standing = credits.plan?.standing;
  const renewsWith = renews(credits) && planPayer(credits)?.key === method.key;
  const when =
    standing?.kind === "active"
      ? `on ${dayOnOneLine(standing.until * 1000, { now })}`
      : "at once";
  const ends = renewsWith
    ? `The plan renews with ${method.name}, so disconnecting ends the plan ` +
      `${when} unless you choose another payment method. `
    : "";
  return {
    title: `Disconnect ${method.name}?`,
    body: `${ends}Revoke the connection in your wallet too.`,
  };
}

/**
 * Whether the plan renews: its switch is on, as it is while due, and its
 * method can pay.
 */
export function renews(credits: CreditsView): boolean {
  const standing = credits.plan?.standing;
  const on =
    standing?.kind === "due" ||
    (standing?.kind === "active" && standing.renews);
  return on && !!planPayer(credits);
}
