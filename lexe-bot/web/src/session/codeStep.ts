/**
 * The code step of a sign-up or a sign-in by email, kept in this tab's
 * `sessionStorage` while it lasts. A phone's browser often reloads a tab
 * while its user reads the mail, and the core then holds the step no more.
 * So a load that finds it kept, signed out, takes it up again by
 * `resume_code`, which asks for the password again. The record holds what that intent takes,
 * the flow too, which is no use without the mailed code, and never the
 * password.
 */

import type { Intent, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";

/** What the record holds: `resume_code`'s fields. */
type Kept = Omit<Extract<Intent, { kind: "resume_code" }>, "kind">;
/** A record as stored: one kept by an older client has no `invite_months`. */
type Stored = Omit<Kept, "invite_months"> & { invite_months?: number };

const KEY = "lexe-bot:code-step";
/**
 * The sessions through which a code step may go on: the core takes its code,
 * or the client starts, here or in another tab.
 */
const GOING_ON: SessionView["kind"][] = [
  "starting",
  "open_elsewhere",
  "working",
];
/** How long a mailed code works, as lexe.bot's `CODE_TTL`. */
export const CODE_TTL_MS = 10 * 60 * 1000;

/**
 * Follows the session: keeps the code step while it shows, takes it up
 * again at the load's first sign-out, and forgets it once the step ends any
 * way: done, given up, signed in, refused for good, or too old.
 */
export class CodeStep {
  /** Whether this load has looked for a kept step. */
  #looked = false;

  follow(session: SessionView | null): void {
    if (!session || GOING_ON.includes(session.kind)) return;
    const first = !this.#looked;
    this.#looked = true;
    if (session.kind === "awaiting_code") {
      const { task, flow, email, mail_kept, invite, invite_months, mailed_at } =
        session;
      const step: Kept = {
        task,
        flow,
        email,
        mail_kept,
        invite,
        invite_months,
        mailed_at,
      };
      write(JSON.stringify(step));
      return;
    }
    const kept = session.kind === "signed_out" && first ? read() : null;
    if (kept) dispatch({ kind: "resume_code", ...kept });
    else write(null);
  }
}

/** The step kept, unless its last code has expired. */
function read(): Kept | null {
  try {
    const kept = JSON.parse(sessionStorage.getItem(KEY) ?? "null");
    return isKept(kept) && Date.now() - kept.mailed_at < CODE_TTL_MS
      ? { ...kept, invite_months: kept.invite_months ?? 0 }
      : null;
  } catch {
    return null;
  }
}

/** Keeps `json`, or with null forgets the step. */
function write(json: string | null): void {
  try {
    if (json === null) sessionStorage.removeItem(KEY);
    else sessionStorage.setItem(KEY, json);
  } catch {
    // Storage is off: a reload then starts over.
  }
}

function isKept(kept: unknown): kept is Stored {
  const { task, flow, email, mail_kept, invite, invite_months, mailed_at } =
    (kept ?? {}) as Record<string, unknown>;
  return (
    (task === "sign_up" || task === "sign_in") &&
    typeof flow === "string" &&
    typeof email === "string" &&
    typeof mail_kept === "boolean" &&
    (invite === null || typeof invite === "string") &&
    (invite_months === undefined || typeof invite_months === "number") &&
    typeof mailed_at === "number"
  );
}
