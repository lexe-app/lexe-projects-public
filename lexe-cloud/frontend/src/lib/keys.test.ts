import { expect, test } from "vitest";
import { deriveUserKey, parseRootSecret, signRequest } from "./keys";

// The vectors `lexe_cloud_core` pins, in `keys.rs` and `api.rs`: `R` is 32
// zero bytes.
const ROOT_SECRET = new Uint8Array(32);
const USER_PK =
  "7b3e843cd481ce58fa75aeea6274c7ed7716cf836c24348a7e865488fd506d1e";

test("derives the same user_pk as Rust", () => {
  expect(deriveUserKey(ROOT_SECRET).userPk).toBe(USER_PK);
});

// `a_request_signed_for_this_site_verifies`'s.
test("signs the same bytes as Rust", () => {
  const key = deriveUserKey(ROOT_SECRET);
  const fields = { lifetime_secs: 600 };
  const req = signRequest(key, "auth", 1_700_000_000, fields, "app.lexe.cloud");
  expect(req).toEqual({
    user_pk: USER_PK,
    payload: `{"kind":"auth","user_pk":"${USER_PK}","issued_at":1700000000,"lifetime_secs":600,"site":"app.lexe.cloud"}`,
    sig:
      "46bc43de6433543e921367c2162b3883f21b849da090deb42a13c4a4903bec22" +
      "66e5e9123cf9bfdacc7712ea0298173bf47f5248751668fc5baa4793d7d83e07",
  });
});

test("parses secrets as shown", () => {
  const hex = "0f".repeat(32);
  const spaced = hex.toUpperCase().replace(/(.{8})/g, "$1 ");
  expect(parseRootSecret(spaced)).toEqual(new Uint8Array(32).fill(0x0f));
  expect(() => parseRootSecret("0f".repeat(31))).toThrow();
  expect(() => parseRootSecret("zz".repeat(32))).toThrow();
});
