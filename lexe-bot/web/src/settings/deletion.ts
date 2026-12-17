/** Deleting the account: what it deletes, as its confirm screen says. */

import type {
  AccountDeletion,
  CreditsView,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { planPayer, renews } from "../credits/methods";
import { day } from "../lib/format";

/**
 * What deleting the account deletes, one line each, of those that apply:
 * by its homes, and by its credit, plan, card and wallets, once `credits`
 * is read.
 */
export function deletedLines(
  homes: HomeView[],
  credits: CreditsView | null,
  now = Date.now(),
): string[] {
  const lines = ["Your chats and routines, on every device."];
  const cloud = (home: HomeView) =>
    home.kind === "cloud" && home.state.kind !== "no_computer";
  if (homes.some(cloud)) {
    lines.push("Your cloud computer and every file on it.");
  }
  if (homes.some((home) => home.kind === "machine")) {
    lines.push(
      "lexe.bot on your own computers stops working. Their files stay.",
    );
  }
  if (!credits) return lines;

  const { balance, balance_micro, plan, methods } = credits;
  if (balance_micro > 0) {
    lines.push(`Your balance of ${balance}. It is not refunded.`);
  }
  if (plan?.standing.kind === "active") {
    const until = day(plan.standing.until * 1000, { now });
    lines.push(
      `The rest of your plan, paid until ${until}. It is not refunded.`,
    );
  }
  if (methods.card) {
    const byCard = renews(credits) && planPayer(credits)?.key === "card";
    lines.push(
      byCard
        ? "Your saved payment method, and the plan's renewal."
        : "Your saved payment method.",
    );
  }
  if (methods.wallets.length === 1) {
    lines.push(
      "lexe.bot's connection to your wallet. Revoke it in your wallet too.",
    );
  } else if (methods.wallets.length > 1) {
    lines.push(
      "lexe.bot's connections to your wallets. Revoke them in your wallets " +
        "too.",
    );
  }
  return lines;
}

/** What the screen says while `deletion` is under way, if it is. */
export function deletingLine(deletion: AccountDeletion | null): string | null {
  switch (deletion?.kind) {
    case "stretching":
      return "Checking your password…";
    case "disconnecting":
      return "Disconnecting your mail and calendar…";
    case "deleting":
      return "Deleting your account…";
    default:
      return null;
  }
}
