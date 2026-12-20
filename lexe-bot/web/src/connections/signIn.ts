/**
 * Signing in at a provider or a service to connect it to a home, in the
 * `BlankTab` of the click that asked. Whoever opens a flow's link could
 * sign in with an account of their own in the user's place, so the link
 * goes to that tab alone: never to a route, a log or the page. A connect
 * that the core refuses closes the tab, and its error goes to the click's
 * form.
 */

import type {
  ConnectionProvider,
  ConnectTarget,
  DrawnOpening,
  ErrorView,
  Grant,
  HomeView,
  Intent,
  Secret,
} from "../../wasm/lexe_bot_wasm.js";
import { BlankTab } from "../lib/tab";
import { dispatch, taken } from "../lib/views.svelte";

export type FirstChat = { opening: DrawnOpening; model: string | null };

const signInTab = new BlankTab();
/**
 * The home whose flow the last connect started, and whether the tab waits
 * for its sign-in. Until the views show that flow start, they show the
 * flow it replaced, so `started` says whether they have.
 */
let waiting: { home: string; tab: boolean; started: boolean } | null = null;

/**
 * On a click: connects `grants` at `provider` on `home`, with a tab, or
 * gives `refused` why not. With `firstChat`, the opening's connect line
 * asked, so mail connected starts the account's first chat.
 */
export function connect(
  home: string,
  provider: ConnectionProvider,
  grants: Grant[],
  refused: (error: ErrorView) => void,
  firstChat?: FirstChat,
): void {
  const intent = {
    kind: "connect",
    home,
    provider,
    grants,
    ...(firstChat && { opening: firstChat.opening }),
    ...(firstChat?.model && { first_chat_model: firstChat.model }),
  } as const;
  start(home, true, intent, refused);
}

/**
 * On a click: connects `target` on `home` by a pasted `token`, else by a
 * sign-in, with a tab, or gives `refused` why not.
 */
export function connectConnector(
  home: string,
  target: ConnectTarget,
  token: Secret | null,
  refused: (error: ErrorView) => void,
): void {
  const intent = { kind: "connect_connector", home, target, token } as const;
  start(home, !token, intent, refused);
}

/** Sends `intent`, which starts `home`'s flow, with a tab if it signs in. */
function start(
  home: string,
  tab: boolean,
  intent: Intent,
  refused: (error: ErrorView) => void,
): void {
  if (tab) signInTab.start();
  else signInTab.drop();
  waiting = { home, tab, started: false };
  dispatch(intent, (error) => {
    signInTab.drop();
    waiting = null;
    refused(error);
  });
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
    if (!waiting.started) taken();
    waiting.started = true;
    return;
  }
  if (!waiting.started) return;

  if (state?.kind === "open" && waiting.tab) signInTab.go(state.link);
  else signInTab.drop();
  waiting = null;
}

/** On a click: an open flow's sign-in, for when the first tab was blocked. */
export function openSignIn(link: Secret): void {
  waiting = null;
  signInTab.start();
  signInTab.go(link);
}
