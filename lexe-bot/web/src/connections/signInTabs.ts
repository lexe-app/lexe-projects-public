import { SvelteSet } from "svelte/reactivity";
import type {
  ConnectFlowView,
  ConnectionProvider,
  ErrorView,
  Grant,
  HomeView,
  Secret,
} from "../../wasm/lexe_bot_wasm.js";
import { BlankTab } from "../lib/tab";

export type SignInMode = "automatic" | "manual";
type Refusal = (error: ErrorView) => void;
type Target = {
  provider: ConnectionProvider;
  grants: readonly Grant[];
  /** The core supplies the name for an unnamed server at Starting. */
  connector: string | null | undefined;
};
type Launch = {
  target: Target;
  tab: BlankTab | null;
  /** Cleared at Starting, once the core has taken the intent. */
  stopRefusal: (() => void) | null;
};
const pending = new Map<string, Launch>();
// Suppress even a queued Open on every card until the dismissal arrives.
const dismissed = new SvelteSet<string>();

function retire(home: string): void {
  const launch = pending.get(home);
  if (!launch) return;
  pending.delete(home);
  launch.stopRefusal?.();
  launch.tab?.drop();
}

export function dismissSignIn(home: string): void {
  retire(home);
  dismissed.add(home);
}

export function forgetSignIns(): void {
  for (const home of pending.keys()) retire(home);
  dismissed.clear();
}

/** Only automatic sign-in reserves a tab during the consent click. */
export function reserveSignIn(
  home: string,
  mode: SignInMode | "token",
  target: Target,
  refused: Refusal,
  taken: (refused: Refusal) => void,
): Refusal | null {
  const previous = pending.get(home);
  if (previous && matches(previous.target, target)) return null;
  retire(home);
  dismissed.delete(home);
  const tab = mode === "automatic" ? new BlankTab() : null;
  tab?.start();
  const launch: Launch = { tab, target, stopRefusal: () => taken(refuse) };
  function refuse(error: ErrorView) {
    if (pending.get(home) !== launch || !launch.stopRefusal) return;
    retire(home);
    refused(error);
  }
  pending.set(home, launch);
  return refuse;
}

function matches(flow: Target, target: Target): boolean {
  return (
    flow.provider === target.provider &&
    flow.grants.length === target.grants.length &&
    flow.grants.every((grant, i) => grant === target.grants[i]) &&
    flow.connector === target.connector
  );
}

/** Observe every update, even when Starting and Open render together. */
export function followSignIn(homes: readonly HomeView[]): void {
  for (const id of dismissed) {
    const home = homes.find((h) => h.id === id);
    if (!home?.connect.flow) dismissed.delete(id);
  }
  for (const [id, launch] of pending) {
    const home = homes.find((h) => h.id === id);
    if (!home) {
      retire(id);
      continue;
    }
    const { flow } = home.connect;
    // Before Starting we may still see the previous flow.
    if (launch.stopRefusal && flow?.state.kind !== "starting") continue;
    if (
      flow?.state.kind === "starting" &&
      flow.connector !== null &&
      launch.target.connector === undefined
    ) {
      launch.target.connector = flow.connector;
    }
    if (!launch.tab || !flow || flow.pasted || !matches(flow, launch.target)) {
      retire(id);
      continue;
    }
    if (flow.state.kind === "starting") {
      launch.stopRefusal?.();
      launch.stopRefusal = null;
      continue;
    }
    const link = signInLink(id, flow);
    if (link) launch.tab.go(link);
    retire(id);
  }
}

/** Check at the click too, even if the page hasn't rendered an expiry yet. */
export function signInLink(
  home: string,
  flow: ConnectFlowView | null | undefined,
  now = Date.now(),
): Secret | null {
  if (!flow || flow.pasted || flow.state.kind !== "open") return null;
  if (dismissed.has(home)) return null;
  const { link, expires_at } = flow.state;
  if (!Number.isFinite(expires_at) || expires_at * 1000 <= now) return null;
  return /^https?:\/\/\S+$/i.test(link) && URL.canParse(link) ? link : null;
}

/** Opens a tab on request, even if the browser blocked the first one. */
export function openSignIn(home: string, link: Secret): void {
  retire(home);
  const tab = new BlankTab();
  tab.start();
  tab.go(link);
}
