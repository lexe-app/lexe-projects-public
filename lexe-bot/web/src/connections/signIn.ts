/**
 * Whoever opens a flow's link can connect their own account. Send it
 * only to the sign-in tab or, on an explicit click, the clipboard.
 */

import type {
  ConnectionProvider,
  ConnectTarget,
  DrawnOpening,
  ErrorView,
  Grant,
  Secret,
} from "../../wasm/lexe_bot_wasm.js";
import { dispatch, taken, views } from "../lib/views.svelte";
import { flowPanel } from "./connections";
import { reserveSignIn, type SignInMode } from "./signInTabs";

export type FirstChat = {
  opening: DrawnOpening;
  model?: string | null;
  effort?: string;
  names_effort?: boolean;
};

// A second card can submit before Starting renders. An identical restart
// needn't produce another Starting update, so keep the original launch.
function canStart(home: string): boolean {
  const live = views.homes.find((h) => h.id === home);
  if (!views.signInSession || !live) return false;
  return flowPanel(live.connect.flow).kind === "choices";
}

/**
 * When the opening invites the user to connect mail, `firstChat` tells
 * the core to start the first chat once mail connects.
 */
export function connect(
  home: string,
  provider: ConnectionProvider,
  grants: Grant[],
  mode: SignInMode,
  refused: (error: ErrorView) => void,
  firstChat?: FirstChat,
): void {
  if (!canStart(home)) return;
  const intent = {
    kind: "connect",
    home,
    provider,
    grants,
    ...(firstChat && { opening: firstChat.opening }),
    ...(firstChat?.model && { first_chat_model: firstChat.model }),
    ...(firstChat?.effort && { first_chat_effort: firstChat.effort }),
    ...(firstChat?.names_effort && { first_chat_names_effort: true }),
  } as const;
  const target = { provider, grants, connector: null };
  const reject = reserveSignIn(home, mode, target, refused, taken);
  if (reject) dispatch(intent, reject);
}

export function connectConnector(
  home: string,
  target: ConnectTarget,
  token: Secret | null,
  mode: SignInMode,
  refused: (error: ErrorView) => void,
  name?: string,
): void {
  if (!canStart(home)) return;
  const intent = { kind: "connect_connector", home, target, token } as const;
  const connector = target.kind === "address" ? target.name || undefined : name;
  const service = { provider: "unknown", grants: [], connector } as const;
  const launch = token === null ? mode : "token";
  const reject = reserveSignIn(home, launch, service, refused, taken);
  if (reject) dispatch(intent, reject);
}
