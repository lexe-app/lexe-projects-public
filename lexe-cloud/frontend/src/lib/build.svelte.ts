/**
 * Whether this tab runs an earlier build of the web app than the server
 * serves now, as after a deploy: the entry script this document loaded
 * differs from the one `/app` serves. The page says so. It reloads by
 * itself only for a part of its build that the server no longer has, where
 * a reload loses nothing (`reloadIfOutdated`): elsewhere, one could lose a
 * typed root secret or an open desktop.
 */

export const build = $state<{ outdated: boolean }>({ outdated: false });

/** The check under way, which a second one waits for. */
let checking: Promise<void> | null = null;

/**
 * Compares this document's entry script, `loaded`, with the one `/app`
 * serves now, as `fetchApp` fetches it, and marks this tab outdated if they
 * differ. A server that doesn't answer leaves it as it was.
 */
export function checkBuild(
  loaded: string | null = loadedEntry(),
  fetchApp = fetchServed,
): Promise<void> {
  if (build.outdated || !loaded) return Promise.resolve();
  checking ??= compare(loaded, fetchApp).finally(() => {
    checking = null;
  });
  return checking;
}

async function compare(
  loaded: string,
  fetchApp: () => Promise<Response>,
): Promise<void> {
  try {
    const resp = await fetchApp();
    const served = resp.ok ? entryScript(await resp.text()) : null;
    if (served && served !== loaded) build.outdated = true;
  } catch {
    // Unknown until the next check.
  }
}

/**
 * Reloads this tab if it runs an earlier build than the server serves, as
 * once a deploy removed a part of it that the page has yet to load, but at
 * most once per build in `reloaded`, so that a server missing a part of its
 * own build never reloads the tab in a loop. Never resolves if it reloads.
 */
export async function reloadIfOutdated(
  loaded: string | null = loadedEntry(),
  fetchApp = fetchServed,
  reloaded: Pick<Storage, "getItem" | "setItem"> = sessionStorage,
  reload = () => location.reload(),
): Promise<void> {
  await checkBuild(loaded, fetchApp);
  const key = `lexe-cloud.reloaded-from:${loaded}`;
  if (!build.outdated || reloaded.getItem(key) !== null) return;
  reloaded.setItem(key, "1");
  reload();
  await new Promise(() => {});
}

/** The entry script of an HTML page of the app: its first module script. */
export function entryScript(html: string): string | null {
  const tag = html.match(/<script\b[^>]*\btype="module"[^>]*>/)?.[0];
  return tag?.match(/\bsrc="([^"]+)"/)?.[1] ?? null;
}

/** `/app` as the server serves it now. */
function fetchServed(): Promise<Response> {
  return fetch("/app", { cache: "no-store" });
}

/** This document's entry script. */
function loadedEntry(): string | null {
  const script = document.querySelector('script[type="module"][src]');
  return script?.getAttribute("src") ?? null;
}
