/**
 * Takes a mailed link's token from the address's fragment, and clears it
 * from the address bar at once, so that the token lives in this page's
 * memory alone. The fragment keeps it from servers, logs and referrers.
 */
export function takeToken(): string | null {
  const token = location.hash.slice(1);
  history.replaceState(history.state, "", location.pathname + location.search);
  return token || null;
}
