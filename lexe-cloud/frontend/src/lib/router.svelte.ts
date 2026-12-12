/** Minimal History API router: the current path plus `navigate`. */

import { tick } from "svelte";

/** Strips trailing slashes, so `/app/` matches `/app`. */
function currentPath(): string {
  return location.pathname.replace(/\/+$/, "") || "/";
}

// Under node, for prerendering, there is no `location` or `window`.
const inBrowser = typeof window !== "undefined";

export const router = $state({ path: inBrowser ? currentPath() : "/" });

if (inBrowser) {
  window.addEventListener("popstate", () => {
    router.path = currentPath();
  });
}

/**
 * Goes to `path` without a page load. Like a browser, replaces the history
 * entry (rather than adding one) for the current path or when `replace` is set,
 * and scrolls to the `#fragment` if there is one, else to the top.
 */
export function navigate(path: string, { replace = false } = {}): void {
  if (replace || path === location.pathname + location.search + location.hash) {
    history.replaceState(null, "", path);
  } else {
    history.pushState(null, "", path);
  }
  router.path = currentPath();
  if (location.hash) {
    scrollToHash();
  } else {
    window.scrollTo(0, 0);
  }
}

/** Scrolls to the element named by `location.hash` once the page renders. */
export async function scrollToHash(): Promise<void> {
  await tick();
  let id = location.hash.slice(1);
  try {
    id = decodeURIComponent(id);
  } catch {
    // A malformed escape, like `#%E0`: look it up as is.
  }
  document.getElementById(id)?.scrollIntoView();
}
