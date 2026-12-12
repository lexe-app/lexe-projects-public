/**
 * The account's email, for receipts: verified once the code mailed to it is
 * entered, on the Account card or by the mail's link to `/code#<code>`.
 */

import type { Account, EmailCode } from "../api";

/** What the Account card's Email row shows. */
export type EmailRow =
  | { kind: "none" }
  /** Receipts go to it once verified; `code` is the one in flight, if any. */
  | { kind: "unverified"; email: string; code: EmailCode | null }
  | { kind: "verified"; email: string };

export function emailRow(account: Account): EmailRow {
  const { email } = account;
  if (!email) return { kind: "none" };
  if (account.email_verified) return { kind: "verified", email };
  return { kind: "unverified", email, code: account.email_code ?? null };
}

/**
 * A code's characters, without any dash: lowercase base32, 6 as mailed, or
 * 8 as older mail printed them.
 */
const CODE = /^([a-z2-7]{6}|[a-z2-7]{8})$/;

/**
 * The code in a `/code` link's fragment, as the mail prints it, like
 * `k7mq3x`, or an older mail's `k7mq-3xzp`; `null` if it holds none. Case,
 * dashes and whitespace aside, as a code is typed.
 */
export function codeFromHash(hash: string): string | null {
  let raw = hash.replace(/^#/, "");
  try {
    raw = decodeURIComponent(raw);
  } catch {
    return null;
  }
  const chars = raw.replace(/[-\s]/g, "").toLowerCase();
  if (!CODE.test(chars)) return null;
  return chars.length === 8 ? `${chars.slice(0, 4)}-${chars.slice(4)}` : chars;
}

/**
 * What `/code` does with its code, once it knows the account this browser
 * is signed in to: `"verify"` its unverified address, or `"show"` the code
 * to enter where the account is signed in. `null` while the session loads.
 */
export function codeAction(
  account: Account | null | undefined,
): "verify" | "show" | null {
  if (account === undefined) return null;
  return account?.email && !account.email_verified ? "verify" : "show";
}
