/**
 * That the account was deleted, or reset, or its password changed, as the
 * start screen's notice, in every tab of this origin. The core tells only
 * the tab that holds the device's account. That tab tells the others, which
 * hold nothing, on a `BroadcastChannel`, so each shows the start screen with
 * the same notice rather than "open in another tab". A tab that opens an
 * account again tells them to forget it.
 */

import type { ErrorView, SessionView } from "../../wasm/lexe_bot_wasm.js";

/** Where a tab posts `{ notice }`: the notice, or null to forget it. */
const CHANNEL = "lexe-bot:account-gone";
/** The core's errors that say the account is gone. */
const GONE: ErrorView["kind"][] = [
  "account_deleted",
  "account_reset",
  "password_changed",
];

/** The notice as this tab knows it, from its own session or another tab. */
export class GoneNotice {
  notice = $state.raw<ErrorView | null>(null);
  #channel = new BroadcastChannel(CHANNEL);

  constructor() {
    this.#channel.onmessage = ({ data }) => {
      const notice = data?.notice;
      if (notice === null || isGone(notice)) this.notice = notice;
    };
  }

  /** Takes the notice from this tab's `session`, and tells the others. */
  follow(session: SessionView | null): void {
    const error = session?.kind === "signed_out" ? session.error : null;
    if (error && GONE.includes(error.kind)) this.#set(error);
    else if (session?.kind === "ready") this.#set(null);
  }

  close(): void {
    this.#channel.close();
  }

  #set(notice: ErrorView | null): void {
    if (notice?.message === this.notice?.message) return;
    this.notice = notice;
    this.#channel.postMessage({ notice });
  }
}

/** Whether `data`, from another tab, is a notice that the account is gone. */
function isGone(data: unknown): data is ErrorView {
  const { kind, message } = (data ?? {}) as Partial<ErrorView>;
  return !!kind && GONE.includes(kind) && typeof message === "string";
}
