import { mount, unmount } from "svelte";
import { plainClick } from "../lib/router.svelte";
import { shownAs } from "./files";
import PageDialog from "./PageDialog.svelte";

/** A page opened over the app, and the step of the tab's history it added. */
type Opened = { home: string; path: string; step: string; href: string };

/** The page last opened. */
let last: Opened | null = null;
/** Whether the tab's current entry is the last page's step. */
let onStep = false;
/** What closes the open page's dialog, and what takes it away. */
let current: { close: () => void; drop: () => void } | null = null;
let opened = 0;

/**
 * Opens the page that the file at `path` on home `home` holds, over the app.
 * Opening it adds a step to the tab's history at the same address, so that
 * Back closes it and Forward opens it again. One page opens at a time, and
 * another takes this one's step.
 */
export function openPage(home: string, path: string): void {
  // Unique across loads of the tab, whose entries outlive a load.
  const step = `${performance.timeOrigin}/${++opened}`;
  const state = { ...history.state, page: step };
  if (onStep) history.replaceState(state, "");
  else history.pushState(state, "");
  onStep = true;
  last = { home, path, step, href: location.href };
  show(last);
}

/**
 * Opens the page for click `e` on a link to the file at `path` on home
 * `home`, if the file is a page and the click a plain one. Returns whether
 * it did.
 */
export function viewPage(e: MouseEvent, home: string, path: string): boolean {
  if (shownAs(path)?.kind !== "page" || !plainClick(e)) return false;
  e.preventDefault();
  openPage(home, path);
  return true;
}

/** Mounts `page`'s dialog in place of any open one. */
function show(page: Opened): void {
  current?.drop();
  const drop = () => {
    if (current?.drop !== drop) return;
    current = null;
    unmount(dialog);
  };
  const onclose = () => {
    if (current?.drop !== drop) return;
    drop();
    // Close, Escape or a lock closed the page on its step, so the step goes.
    if (stepHere() === page.step) history.back();
    else onStep = false;
  };
  const dialog = mount(PageDialog, {
    target: document.body,
    props: { home: page.home, path: page.path, onclose },
  });
  current = { close: () => dialog.close(), drop };
}

/** The step that the tab's current entry is, if it is one. */
function stepHere(): unknown {
  return (history.state as { page?: unknown } | null)?.page;
}

// Leaving the last page's step closes the page, and coming back opens it.
// This listener comes after the router's, which this module imports, and
// before every component's, so on a move between the step and the entry
// under it, whose address is the same, nothing else acts.
addEventListener("popstate", (e) => {
  if (!last) return;
  const here = stepHere() === last.step;
  if (here === onStep) return;
  onStep = here;
  if (location.href === last.href) e.stopImmediatePropagation();
  if (here) show(last);
  else current?.close();
});
