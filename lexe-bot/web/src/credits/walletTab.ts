/**
 * An NWC wallet's page, where the user approves a connection: in a tab
 * opened on the click that asked, and disowned, as Stripe's is
 * (`BlankTab`). The wallet sends the tab back to `/connect/nwc/return`,
 * which hands its query to this page on a `BroadcastChannel`, which only
 * this origin's pages share.
 */

import { dispatch } from "../lib/views.svelte";

/**
 * Where the return page posts `{ kind: "returned", query, at }`, and the
 * tab that takes the query answers `{ kind: "taken", query }`.
 */
const CHANNEL = "lexe-bot:wallet-return";
/** How long the return page waits for a tab to take its query. */
const HAND_BACK_MS = 1500;
/**
 * How old a query a tab still takes: less than the return page waits, so a
 * tab that slept through the wait never sends one the page sent itself.
 */
const FRESH_MS = 1000;

/** A tab for a wallet's page, opened on a click, and its return. */
export class WalletTab {
  #tab: Window | null = null;
  /** The page the tab was pointed at, which it keeps. */
  #url: string | null = null;
  /** Where the return page posts its query, while the tab's flow is open. */
  #channel: BroadcastChannel | null = null;

  constructor(
    /** Opens a tab at a URL, or null if the browser blocks it. */
    private readonly open: (url: string) => Window | null = (url) =>
      window.open(url, "_blank"),
  ) {}

  /**
   * On the click that asks for a wallet's page: a blank tab for it, unless
   * one is blocked, whose return this page listens for.
   */
  start(): void {
    this.drop();
    const tab = this.open("about:blank");
    if (!tab) return;
    // The wallet's page gets no hold on this one.
    tab.opener = null;
    this.#tab = tab;
    this.#channel = new BroadcastChannel(CHANNEL);
    this.#channel.onmessage = (e) => this.#take(e);
  }

  /** Points the blank tab at `url`, once; false without one to point. */
  go(url: string): boolean {
    const tab = this.#tab;
    if (!tab || tab.closed || this.#url === url) return false;
    this.#url = url;
    tab.location.href = url;
    return true;
  }

  /** On a click: `url` in a tab of its own. Whether the browser opened it. */
  openPage(url: string): boolean {
    this.start();
    return this.go(url);
  }

  /**
   * Sends the core a fresh query the return page posted, once; answers it,
   * and closes the tab.
   */
  #take({ data }: MessageEvent): void {
    const { kind, query, at } = data ?? {};
    const returned =
      kind === "returned" &&
      typeof query === "string" &&
      typeof at === "number";
    if (!returned || Date.now() - at > FRESH_MS) return;
    dispatch({ kind: "wallet_returned", query });
    this.#channel?.postMessage({ kind: "taken", query });
    this.drop();
  }

  /** Closes the tab, if it still can, and stops listening: the flow ended. */
  drop(): void {
    if (this.#tab && !this.#tab.closed) this.#tab.close();
    this.#channel?.close();
    this.#tab = null;
    this.#url = null;
    this.#channel = null;
  }
}

export const walletTab = new WalletTab();

/**
 * On the return page: posts `query` to the tab whose flow opened the
 * wallet's page. Whether a tab took it; if none did in time, none is open,
 * and this page sends it itself.
 */
export function handBack(query: string): Promise<boolean> {
  const channel = new BroadcastChannel(CHANNEL);
  return new Promise((resolve) => {
    const done = (taken: boolean) => {
      clearTimeout(timer);
      channel.close();
      resolve(taken);
    };
    const timer = setTimeout(() => done(false), HAND_BACK_MS);
    channel.onmessage = ({ data }) => {
      if (data?.kind === "taken" && data.query === query) done(true);
    };
    channel.postMessage({ kind: "returned", query, at: Date.now() });
  });
}
