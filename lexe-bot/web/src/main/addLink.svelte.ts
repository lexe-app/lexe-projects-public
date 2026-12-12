/**
 * The link of a computer to add, whose secret only its fragment carries. The
 * page takes it from the address at once and keeps it in memory alone, so a
 * reload loses it. This tab's `sessionStorage` keeps only that a computer
 * was being added, for the page to then say to open the link again.
 */

import type { AttachState } from "../../wasm/lexe_bot_wasm.js";
import { takeFragment } from "../lib/router.svelte";
import { dispatch } from "../lib/views.svelte";

const KEY = "lexe-bot:adding-computer";

export const addLink = $state({
  /** The link's secret, until the account is ready to open it. */
  secret: "",
  /** A computer was being added as this tab reloaded, losing its link. */
  lost: read(),
});

/** Takes the link from the address, for the account to open. */
export function takeAddLink(): void {
  addLink.secret = takeFragment();
  addLink.lost = false;
}

/** Opens `link`, which a person opened or pasted. */
export function openAddLink(link: string): void {
  dispatch({ kind: "open_attach", link });
  addLink.secret = "";
  addLink.lost = false;
}

/** Keeps whether a computer is being added, as `attach` says. */
export function followAdding(attach: AttachState | null): void {
  const adding =
    attach != null &&
    ["opening", "asking", "waiting", "adding"].includes(attach.kind);
  try {
    if (adding) sessionStorage.setItem(KEY, "1");
    else sessionStorage.removeItem(KEY);
  } catch {
    // Storage is off: a reload then just shows the steps.
  }
}

function read(): boolean {
  try {
    return sessionStorage.getItem(KEY) !== null;
  } catch {
    return false;
  }
}
