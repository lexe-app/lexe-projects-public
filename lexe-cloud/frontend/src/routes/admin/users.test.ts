import { expect, test } from "vitest";
import type { UserRow } from "../../lib/api";
import { matchesUser } from "./users";

const alice: UserRow = {
  user_pk: "df27f7b5667ca2ef3278a928c03807bb5e2827d3aa509d0a596e4378b65933a4",
  email: "Alice@Example.com",
  email_verified: false,
  gate_email: null,
  admin: false,
  sponsor_name: null,
  sponsored_by: null,
  balance_cents: 0,
  desktops: 1,
  sent_bytes: 0,
  created_at: 1_700_000_000,
  frozen_at: null,
};

test("matches a pasted pubkey, whole or in part", () => {
  expect(matchesUser(alice, alice.user_pk)).toBe(true);
  expect(matchesUser(alice, " DF27F7B5 ")).toBe(true);
  // As the app shows it: in groups of 8.
  expect(matchesUser(alice, "df27f7b5 667ca2ef 3278a928")).toBe(true);
  expect(matchesUser(alice, "65933a4")).toBe(true);
  expect(matchesUser(alice, "df27f7b6")).toBe(false);
});

test("matches part of an email", () => {
  expect(matchesUser(alice, "alice@")).toBe(true);
  expect(matchesUser(alice, "example.COM")).toBe(true);
  expect(matchesUser(alice, "bob")).toBe(false);
  expect(matchesUser({ ...alice, email: null }, "alice")).toBe(false);
});

test("matches part of who signed them up", () => {
  const signedUp = { ...alice, gate_email: "Someone@Example.com" };
  expect(matchesUser(signedUp, "someone@")).toBe(true);
  expect(matchesUser(signedUp, "SOMEONE")).toBe(true);
  expect(matchesUser(alice, "someone")).toBe(false);
});

test("matches everyone when blank", () => {
  expect(matchesUser(alice, "")).toBe(true);
  expect(matchesUser(alice, "  ")).toBe(true);
});
