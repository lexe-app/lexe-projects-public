/**
 * Signing in at a provider to connect the user's mail or calendar to a
 * home, in the `BlankTab` of the click that asked. Whoever opens a flow's
 * link could sign in with an account of their own in the user's place, so
 * the link goes to that tab alone: never to a route, a log or the page.
 */

import type {
  ConnectionProvider,
  Grant,
  HomeView,
  Secret,
} from "../../wasm/lexe_bot_wasm.js";
import { BlankTab } from "../lib/tab";
import { dispatch } from "../lib/views.svelte";

const signInTab = new BlankTab();
/**
 * The home whose flow's sign-in the tab waits for. Until the views show
 * that flow start, they show the flow it replaced, so `started` says
 * whether they have.
 */
let waiting: { home: string; started: boolean } | null = null;

/** On a click: connects `grants` at `provider` on `home`, with a tab. */
export function connect(
  home: string,
  provider: ConnectionProvider,
  grants: Grant[],
): void {
  signInTab.start();
  waiting = { home, started: false };
  dispatch({ kind: "connect", home, provider, grants });
}

/**
 * At each change of `homes`: points the click's tab at its flow's sign-in
 * once the flow opens, or closes the tab if the flow ended without one.
 */
export function followSignIn(homes: readonly HomeView[]): void {
  if (!waiting) return;
  const { home } = waiting;
  const state = homes.find((h) => h.id === home)?.connect.flow?.state;
  if (state?.kind === "starting") {
    waiting.started = true;
    return;
  }
  if (!waiting.started) return;

  if (state?.kind === "open") signInTab.go(state.link);
  else signInTab.drop();
  waiting = null;
}

/** On a click: an open flow's sign-in, for when the first tab was blocked. */
export function openSignIn(link: Secret): void {
  waiting = null;
  signInTab.start();
  signInTab.go(link);
}
