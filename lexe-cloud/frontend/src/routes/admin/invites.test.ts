import { expect, test } from "vitest";
import type { InviteRow } from "../../lib/api";
import { inviteState } from "./invites";

const NOW = 1_800_000_000;

const open: InviteRow = {
  id: "ab".repeat(32),
  created_at: NOW - 60,
  created_by: "cd".repeat(32),
  expires_at: NOW + 60,
  note: "For Alice",
  used_by: null,
  used_at: null,
  revoked_at: null,
};

test("an invite is open until used, revoked or lapsed", () => {
  expect(inviteState(open, NOW)).toEqual({ kind: "open" });

  const used = { ...open, used_by: "ef".repeat(32), used_at: NOW - 30 };
  const usedState = { kind: "used", by: used.used_by, at: used.used_at };
  expect(inviteState(used, NOW)).toEqual(usedState);
  // Used before it lapsed, it shows who used it after.
  expect(inviteState(used, NOW + 120).kind).toBe("used");

  const revoked = { ...open, revoked_at: NOW - 30 };
  expect(inviteState(revoked, NOW)).toEqual({ kind: "revoked", at: NOW - 30 });
  expect(inviteState(revoked, NOW + 120).kind).toBe("revoked");

  // It lapses at `expires_at`, as the server has it.
  expect(inviteState(open, NOW + 59).kind).toBe("open");
  expect(inviteState(open, NOW + 60)).toEqual({ kind: "lapsed" });
});
