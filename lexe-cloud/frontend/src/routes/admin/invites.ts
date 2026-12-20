/** The invites card: what each invite is now. */

import type { InviteRow, Timestamp } from "../../lib/api";

/**
 * What an invite is: used, by whom and when, revoked, and when, lapsed
 * unused, or open to a sign-up.
 */
export type InviteState =
  | { kind: "used"; by: string; at: Timestamp }
  | { kind: "revoked"; at: Timestamp }
  | { kind: "lapsed" }
  | { kind: "open" };

/** What `invite` is at `now`, in unix seconds. */
export function inviteState(invite: InviteRow, now: Timestamp): InviteState {
  const { used_by, used_at, revoked_at } = invite;
  if (used_by !== null && used_at !== null) {
    return { kind: "used", by: used_by, at: used_at };
  }
  if (revoked_at !== null) return { kind: "revoked", at: revoked_at };
  if (invite.expires_at <= now) return { kind: "lapsed" };
  return { kind: "open" };
}
