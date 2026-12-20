/**
 * This device's account: the user key from the `R` it keeps, the account
 * that key signed up, and bearer tokens minted with it on demand.
 */

import * as api from "./api";
import { dropInvite, keptInvite } from "./invite";
import {
  deriveUserKey,
  forgetRootSecret,
  loadRootSecret,
  saveRootSecret,
  type UserKey,
} from "./keys";

export const session = $state<{
  /** From this device's `R`; `null` without one. */
  key: UserKey | null;
  /** `undefined` until checked; `null` if `key` has none, or there's no key. */
  account: api.Account | null | undefined;
  /** Whether the account was just deleted, which the welcome page says. */
  deleted: boolean;
}>({ key: null, account: undefined, deleted: false });

/**
 * Whether this device has an account. Its key stands in for the account
 * until that is checked, so a returning visitor isn't offered a sign-in.
 */
export function signedIn(): boolean {
  return session.account === undefined
    ? session.key !== null
    : session.account !== null;
}

/** A token is minted anew once it has less than this left, in seconds. */
const TOKEN_MARGIN_SECS = 60;

/** How long a refused sign-in stands for its key, in milliseconds. */
const REFUSAL_MS = 30_000;

/** The last token minted, and the key it was minted for. */
let token: { userPk: string; auth: api.AuthResponse } | null = null;

/**
 * The last sign-in the site refused with a 4xx, the key it was for, and when.
 * The site counts each sign-in against the address's limit, and a page that
 * polls would otherwise ask again at every poll.
 */
let refused: { userPk: string; error: api.ApiError; at: number } | null = null;

/**
 * Loads this device's key and its account. A tab with an account drops any
 * invite it kept.
 */
export async function loadSession(): Promise<void> {
  const rootSecret = loadRootSecret();
  session.key = rootSecret && deriveUserKey(rootSecret);
  session.account = session.key ? await accountOf(session.key) : null;
  if (session.account) dropInvite();
}

/**
 * Signs in with a saved `rootSecret`, and keeps it on this device. `false`
 * if it has no account, which `signUp` then creates. Signed in, the tab
 * drops any invite it kept.
 */
export async function signIn(rootSecret: Uint8Array): Promise<boolean> {
  const key = deriveUserKey(rootSecret);
  const account = await accountOf(key);
  if (!account) return false;
  saveRootSecret(rootSecret);
  session.key = key;
  session.account = account;
  dropInvite();
  return true;
}

/**
 * Keeps `rootSecret` on this device, first, so a signup whose response is
 * lost still leaves the account reachable, then creates its account, with
 * the invite the tab kept, if any, which it then drops. The caller gives
 * the session the account, so it can change page in the same step, before
 * the page it leaves renders the account.
 */
export async function signUp(
  rootSecret: Uint8Array,
  email: string | null,
): Promise<api.Account> {
  const key = deriveUserKey(rootSecret);
  saveRootSecret(rootSecret);
  session.key = key;
  try {
    const account = await api.signup(key, email, keptInvite());
    dropInvite();
    return account;
  } finally {
    // The 404 of the sign-in before, which the account now answers.
    refused = null;
  }
}

/** Forgets `R` on this device. Without a backup, the account is gone. */
export function forget(): void {
  forgetRootSecret();
  token = null;
  refused = null;
  session.key = null;
  session.account = null;
  session.deleted = false;
}

/** Forgets the account on this device once it is deleted, as `forget` does. */
export function forgetDeleted(): void {
  forget();
  session.deleted = true;
}

/** A bearer token for the session's key. */
export async function bearer(): Promise<string> {
  if (!session.key) throw new Error("Not signed in");
  return tokenFor(session.key);
}

/**
 * The last token, unless it's for another key or expiring, else a new one.
 * For `REFUSAL_MS` after the site refuses `key` a sign-in with a 4xx, its
 * error, without asking again.
 */
async function tokenFor(key: UserKey): Promise<string> {
  const now = Date.now();
  const fresh =
    token?.userPk === key.userPk &&
    token.auth.expires_at - TOKEN_MARGIN_SECS > now / 1000;
  if (fresh) return token!.auth.token;
  if (refused?.userPk === key.userPk && now - refused.at < REFUSAL_MS) {
    throw refused.error;
  }

  try {
    token = { userPk: key.userPk, auth: await api.auth(key) };
  } catch (e) {
    // A failure to reach the site, or its 5xx, is asked again at once.
    if (e instanceof api.ApiError && e.status < 500) {
      refused = { userPk: key.userPk, error: e, at: Date.now() };
    }
    throw e;
  }
  refused = null;
  return token.auth.token;
}

/** `key`'s account, or `null` if it has none. */
async function accountOf(key: UserKey): Promise<api.Account | null> {
  try {
    return await api.getMe(await tokenFor(key));
  } catch (e) {
    // `/auth` answers 404 before signup.
    if (e instanceof api.ApiError && e.status === 404) return null;
    throw e;
  }
}
