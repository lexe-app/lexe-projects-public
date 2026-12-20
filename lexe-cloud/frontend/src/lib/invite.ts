/**
 * An invite link, `/app#invite=<code>`, whose code signs up a key that
 * sign-up's whitelist doesn't admit. The code rides in the fragment, which
 * no browser sends to a server. The tab keeps it in session storage, out of
 * the address bar, so that it lasts through making and saving a root secret
 * but not past the tab, until a sign-up uses it or the tab has an account.
 */

/** The fragment that holds an invite's code, before the code. */
const FRAGMENT = "#invite=";

/** Where this tab keeps the code. */
const INVITE_KEY = "lexe-cloud.invite";

/** The link to `/app` at `origin` that carries the invite `code`. */
export function inviteLink(origin: string, code: string): string {
  return `${origin}/app${FRAGMENT}${code}`;
}

/**
 * Takes an invite link's code out of the address bar and the history, as
 * the page loads, and keeps it for the tab.
 */
export function takeInviteLink(): void {
  if (!location.hash.startsWith(FRAGMENT)) return;
  const code = location.hash.slice(FRAGMENT.length);
  history.replaceState(null, "", location.pathname + location.search);
  if (code) sessionStorage.setItem(INVITE_KEY, code);
}

/** The invite's code this tab keeps, if any. */
export function keptInvite(): string | null {
  return sessionStorage.getItem(INVITE_KEY);
}

/** Forgets the kept code: a sign-up used it, or the tab has an account. */
export function dropInvite(): void {
  sessionStorage.removeItem(INVITE_KEY);
}
