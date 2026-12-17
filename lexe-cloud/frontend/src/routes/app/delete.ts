/** What the dialog that deletes an account says. */

import { usd } from "../../lib/credits/money";

/**
 * What deleting the account takes with it: its desktop, stopped first if
 * `awake`, and its credit of `balanceCents`, if any.
 */
export function deleteWarning(awake: boolean, balanceCents: number): string {
  return [
    "This deletes your account and your desktop, with its disk and everything on it.",
    awake && "Your desktop is awake, and deleting your account stops it.",
    balanceCents > 0 && `Your credit of ${usd(balanceCents)} is lost.`,
    "We keep your payment history. It can't be undone.",
  ]
    .filter(Boolean)
    .join(" ");
}

/**
 * What the dialog says: once Delete account is pressed, what it said then
 * (`atPress`), as the delete puts an awake desktop to sleep while it runs;
 * else `deleteWarning`'s.
 */
export function dialogWarning(
  atPress: string | null,
  awake: boolean,
  balanceCents: number,
): string {
  return atPress ?? deleteWarning(awake, balanceCents);
}
