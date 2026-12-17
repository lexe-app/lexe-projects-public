/**
 * Where a payment, or a flow that connects a wallet, shows: in the place
 * that started it, which this page keeps while it lasts, so that coming
 * back to the page shows it there, its chooser open. The core keeps one
 * payment and one flow; where it doesn't say from where, as after a reload,
 * each shows by what it is for.
 *
 * And what follows them, wherever the user is: a payment paid is said and
 * goes, as does a "Retry now" that failed, which the plan's card says; a
 * change of the plan's method is said once it holds; a wallet connected
 * from a chooser is then picked in it.
 */

import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type {
  ConnectHow,
  ConnectView,
  CreditsView,
  PaymentView,
  PayWith,
} from "../../wasm/lexe_bot_wasm.js";
import { dispatch, onAccountGone } from "../lib/views.svelte";
import { toast } from "../ui/toast.svelte";
import { keyOf } from "./methods";
import { type PayIntent, paidWords, pay, stripeTab } from "./payment";
import { flowPanel, NWC_WALLETS } from "./wallet";
import { walletTab } from "./walletTab";

/**
 * A place on the page that pays or connects: the plan's chooser, its "Retry
 * now", extra credits' chooser, the payment methods' "Add", or a wallet's
 * "Connect again", by its id.
 */
export type Place = "plan" | "retry" | "extra" | "add" | `wallet:${number}`;

class Places {
  /** The choosers open, which leaving the page leaves open. */
  readonly open = new SvelteSet<Place>();
  /** Each chooser's pick, by its place, as a row's key. */
  readonly picks = new SvelteMap<Place, string>();
  /** Where the payment last started was, and what asked for it. */
  payment = $state.raw<{ place: Place; intent: PayIntent } | null>(null);
  /** Where the flow last started was. */
  flow = $state.raw<Place | null>(null);
  /** "Retry now" failed just now, which the plan's card says. */
  tried = $state(false);
  /** The amount typed for extra credits, while their chooser is open. */
  dollars = $state<string | null>(null);
}

export const places = new Places();

/** The plan's method a change asked for, until the change ends. */
let changing: { by: PayWith; seen: boolean } | null = null;
/** Whether the payment the follower ended last is still the core's. */
let ended = false;
/** Whether the flow the follower ended last is still the core's. */
let connected = false;

/** Forgets every place, as the account goes. */
export function forgetPlaces(): void {
  places.open.clear();
  places.picks.clear();
  places.payment = null;
  places.flow = null;
  places.tried = false;
  places.dollars = null;
  changing = null;
  ended = false;
  connected = false;
}

onAccountGone(forgetPlaces);

/** Where `payment` was started, or else where what it is for shows. */
function placeOfPayment({ purpose }: PaymentView): Place {
  if (places.payment) return places.payment.place;
  switch (purpose) {
    case "plan":
      return "plan";
    case "top_up":
      return "extra";
    case "card":
      return "add";
  }
}

/**
 * Whether the follower ends `payment`, as the core is yet to read: paid, or
 * failed as "Retry now"'s, which the plan's card says.
 */
function ending(payment: PaymentView): boolean {
  const { kind } = payment.state;
  return (
    kind === "paid" ||
    (kind === "failed" && placeOfPayment(payment) === "retry")
  );
}

/** Where the payment shows, if one does. */
export function paymentPlace({ payment }: CreditsView): Place | null {
  return payment && !ending(payment) ? placeOfPayment(payment) : null;
}

/** The payment, if it shows in `place`. */
export function paymentIn(
  place: Place,
  credits: CreditsView,
): PaymentView | null {
  return paymentPlace(credits) === place ? credits.payment : null;
}

/**
 * Where `connect` was started, or else where it shows: a wallet it connects
 * again shows it by its row, and any other by the way to add one.
 */
function placeOfFlow({ replaces }: ConnectView): Place {
  if (places.flow) return places.flow;
  return replaces === null ? "add" : `wallet:${replaces}`;
}

/** Where the flow shows, if one does, until it connects. */
export function flowPlace({ connect }: CreditsView): Place | null {
  if (!connect || connect.state.kind === "connected") return null;
  return placeOfFlow(connect);
}

/** The flow's panel, if the flow shows in `place`. */
export function flowIn(place: Place, credits: CreditsView) {
  const { connect, offer } = credits;
  return connect && flowPlace(credits) === place
    ? flowPanel(connect, offer)
    : null;
}

/** Whether `place`'s chooser is open: as asked, or for what shows in it. */
export function isOpen(place: Place, credits: CreditsView): boolean {
  return (
    places.open.has(place) ||
    paymentPlace(credits) === place ||
    flowPlace(credits) === place
  );
}

/** Kinds of payment that wait on the core or a wallet, not the user. */
const BUSY = new Set(["starting", "charging", "unconfirmed"]);

/**
 * Asks for `intent` from `place`, where its payment then shows. One waiting
 * on the user, on Stripe's page or an invoice, gives way to it; one waiting
 * on the core or a wallet doesn't, as the core would refuse it.
 */
export function startPayment(
  place: Place,
  intent: PayIntent,
  credits: CreditsView,
): void {
  const shown = credits.payment?.state.kind;
  if (shown && BUSY.has(shown)) return;
  if (shown === "ready" || shown === "invoice") {
    dispatch({ kind: "dismiss_payment" });
  }
  places.payment = { place, intent };
  if (place === "retry") places.tried = false;
  pay(intent, credits);
}

/** Asks for the payment shown in `place` again, as it was asked. */
export function payAgain(place: Place, credits: CreditsView): void {
  const last = places.payment;
  if (last?.place === place) startPayment(place, last.intent, credits);
}

/** "Cancel" or "Close": the payment shown goes, unless the core keeps it. */
export function dismissPayment(): void {
  dispatch({ kind: "dismiss_payment" });
}

/**
 * Connects a wallet from `place`, again in place of wallet `replaces`; a
 * wallet's page opens in the click's tab.
 */
export function connectWallet(
  place: Place,
  how: ConnectHow,
  replaces: number | null = null,
): void {
  const nwc = how.kind === "nwc" ? how.wallet : null;
  if (NWC_WALLETS.find((w) => w.id === nwc)?.flow === "page") {
    walletTab.start();
  }
  places.flow = place;
  dispatch({ kind: "connect_wallet", how, replaces });
}

/** "Cancel" or "Close": the flow ends, and its wallet's tab closes. */
export function dismissFlow(): void {
  walletTab.drop();
  dispatch({ kind: "dismiss_connect" });
}

/**
 * Closes `place`'s chooser, ending what shows in it: its payment, which the
 * core may keep, and its flow.
 */
export function close(place: Place, credits: CreditsView): void {
  places.open.delete(place);
  if (place === "extra") places.dollars = null;
  if (paymentPlace(credits) === place) dismissPayment();
  if (flowPlace(credits) === place) dismissFlow();
}

/** Makes `by` the plan's method, which says so once it holds. */
export function setPlanMethod(by: PayWith): void {
  changing = { by, seen: false };
  dispatch({ kind: "set_plan_method", by });
}

/**
 * Follows `credits` as the core changes it, on any page: says a payment
 * paid, which goes with its chooser; puts a "Retry now" that failed in the
 * plan's card; says the plan's method changed once it holds; picks a
 * wallet connected from a chooser; and points a wallet's page's tab.
 */
export function followCredits(credits: CreditsView | null): void {
  if (!credits) return;
  followPayment(credits);
  followChange(credits);
  followFlow(credits);
}

function followPayment({ payment }: CreditsView) {
  if (!payment || !ending(payment)) {
    ended = false;
    return;
  }
  // The core shows it until it reads the dismissal.
  if (ended) return;
  ended = true;
  stripeTab.drop();
  const paid = payment.state.kind === "paid";
  if (paid) {
    toast({ message: paidWords(payment), tone: "success" });
    const place = placeOfPayment(payment);
    places.open.delete(place);
    if (place === "extra") places.dollars = null;
  } else {
    places.tried = true;
  }
  dispatch({ kind: "dismiss_payment" });
}

function followChange({ changing: change, methods }: CreditsView) {
  if (!changing) return;
  if (change?.kind === "plan_method") {
    changing.seen = true;
    return;
  }
  if (!changing.seen) return;
  // It ended: it held if the plan's method is the one asked for; if not,
  // the core said why, and the chooser stays.
  const held = methods.plan && keyOf(methods.plan) === keyOf(changing.by);
  changing = null;
  if (!held) return;
  toast({ message: "Payment method changed", tone: "success" });
  places.open.delete("plan");
}

function followFlow(credits: CreditsView) {
  const { connect, offer } = credits;
  const panel = connect && flowPanel(connect, offer);
  // A wallet's page goes to the click's tab once its link comes; the tab
  // closes once the flow ends, or if the link is withheld.
  if (panel?.kind === "open" && panel.page) walletTab.go(panel.link);
  else if (!panel || panel.kind === "ended" || panel.kind === "withheld") {
    walletTab.drop();
  }
  if (connect?.state.kind !== "connected") {
    connected = false;
    return;
  }
  if (connected) return;
  connected = true;
  // Connected from a chooser, the wallet is picked in it; from "Add", the
  // chooser has done its work.
  const place = placeOfFlow(connect);
  if (connect.wallet !== null && (place === "plan" || place === "extra")) {
    places.picks.set(place, `wallet:${connect.wallet}`);
  }
  if (place === "add") places.open.delete("add");
  dispatch({ kind: "dismiss_connect" });
}
