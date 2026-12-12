import type { AccountView } from "../../wasm/lexe_bot_wasm.js";

/**
 * An account number as it leaves the page, `1234567894`: copied, written to
 * a file, or filed by a password manager. The page shows it grouped, as the
 * core gives it (`AccountNumber.svelte`).
 */
export function bareAccountNumber(number: string): string {
  return number.replace(/\D/g, "");
}

/**
 * What a password manager files the account's password by: the name it
 * signs in with, its email if it has one, else its number, bare.
 */
export function signInName(account: AccountView): string {
  return account.email ?? bareAccountNumber(account.number);
}
