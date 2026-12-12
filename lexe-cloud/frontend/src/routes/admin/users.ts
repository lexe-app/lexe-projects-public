/** The users table's filter. */

import type { UserRow } from "../../lib/api";

/**
 * Whether `user` matches `query`: all or part of their account pubkey, as
 * pasted, spaces aside, or part of their email or of who signed them up.
 * Everyone matches a blank query.
 */
export function matchesUser(user: UserRow, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  return (
    user.user_pk.includes(q.replace(/\s/g, "")) ||
    [user.email, user.gate_email].some(
      (email) => email?.toLowerCase().includes(q) ?? false,
    )
  );
}
