import { expect, test } from "vitest";
import type { Account } from "../api";
import { codeAction, codeFromHash, emailRow } from "./email";

const alice: Account = {
  user_pk: "ab".repeat(32),
  email: "alice@example.com",
  email_verified: false,
  email_code: { mail_kept: true, refused: false },
  admin: false,
  created_at: 1_790_000_000,
  sponsored_by: null,
};

test("the email row is none, unverified with its code, or verified", () => {
  expect(emailRow({ ...alice, email: null })).toEqual({ kind: "none" });
  expect(emailRow(alice)).toEqual({
    kind: "unverified",
    email: "alice@example.com",
    code: { mail_kept: true, refused: false },
  });
  // No code in flight, as after a restart.
  expect(emailRow({ ...alice, email_code: undefined })).toEqual({
    kind: "unverified",
    email: "alice@example.com",
    code: null,
  });
  const verified = { ...alice, email_verified: true, email_code: undefined };
  expect(emailRow(verified)).toEqual({
    kind: "verified",
    email: "alice@example.com",
  });
});

test("a link's code is read as it is typed", () => {
  for (const hash of ["#k7mq3x", "#K7MQ3X", "#k7mq%203x", "k7mq3x"]) {
    expect(codeFromHash(hash)).toBe("k7mq3x");
  }
  // As older mail printed it.
  for (const hash of ["#k7mq-3xzp", "#K7MQ3XZP", "#k7mq%203xzp", "k7mq-3xzp"]) {
    expect(codeFromHash(hash)).toBe("k7mq-3xzp");
  }
  for (const hash of [
    "",
    "#",
    "#k7mq3",
    "#k7mq-3xz",
    "#k7mq-3xzpp",
    "#k1mq3x",
    "#k1mq-3xzp",
    "#%E0",
  ]) {
    expect(codeFromHash(hash)).toBeNull();
  }
});

test("/code verifies only where the account signed in is unverified", () => {
  expect(codeAction(undefined)).toBeNull();
  expect(codeAction(alice)).toBe("verify");
  // Signed out, as a mail scanner is, or signed in with nothing to verify.
  expect(codeAction(null)).toBe("show");
  expect(codeAction({ ...alice, email: null })).toBe("show");
  expect(codeAction({ ...alice, email_verified: true })).toBe("show");
});
