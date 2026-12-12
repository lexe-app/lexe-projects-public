/**
 * An open desktop sleeps once its user leaves it idle for its idle timeout,
 * as a closed one does. The relay can't see input in the sealed session, so
 * the page reports it on the screen's socket, which marks the desktop active
 * (the backend's `relay::INPUT_REPORT`), and warns before the fleet puts the
 * desktop to sleep for want of any.
 *
 * Times are milliseconds as `Date.now()` gives them, which run on while the
 * computer sleeps, as the fleet's clock does.
 */

/** The relay's keepalive: the page reports input at most this often. */
export const REPORT_MS = 30_000;

/**
 * How much earlier than the fleet the page counts the desktop asleep. The
 * fleet counts whole seconds, so may put it to sleep up to a second before
 * its idle timeout has passed since the relay last marked it, and a report
 * sent as the warning ends needs the rest to reach the relay.
 */
export const MARGIN_MS = 5_000;

/** How long before the sleep the warning comes, at most. */
const WARNING_MS = 2 * 60_000;

/**
 * When the page reports its user's input, and how long it warns before the
 * fleet puts the desktop to sleep. The page counts from what it reported,
 * not from the input, and the relay marks the desktop when a report arrives,
 * after it was sent: so the fleet's idle timer never starts before the
 * page's, and its sleep never comes before the page's count runs out.
 */
export class IdleTimer {
  /**
   * When the page last told the relay its user was there: as it made the
   * screen's socket, which the relay marks the desktop active on opening,
   * or as it sent its last report.
   */
  #reportedAt: number;
  /** Whether there was input since, not reported yet. */
  #unreported = false;

  /** For a desktop whose screen's socket the page made at `openedAt`. */
  constructor(openedAt: number) {
    this.#reportedAt = openedAt;
  }

  /**
   * Notes input at `now`, and whether to report it at once: after a
   * keepalive without a report. Else `due` says when. The warning starts a
   * keepalive or more after a report, so input dismisses it at once.
   */
  input(now: number): boolean {
    if (now - this.#reportedAt < REPORT_MS) {
      this.#unreported = true;
      return false;
    }
    this.#report(now);
    return true;
  }

  /**
   * Whether input not reported yet is due as of `now`, a keepalive after the
   * last report. Once due, it counts as reported.
   */
  due(now: number): boolean {
    if (!this.#unreported || now - this.#reportedAt < REPORT_MS) return false;
    this.#report(now);
    return true;
  }

  /**
   * How long the page counts until the desktop sleeps, as of `now`, while it
   * warns of it, and 0 once that has run out; else `null`. It warns for the
   * smaller of 2 minutes and a quarter of the idle timeout, `timeoutSecs`,
   * which is `undefined` for a desktop that never sleeps idle.
   */
  warning(now: number, timeoutSecs: number | undefined): number | null {
    if (timeoutSecs === undefined) return null;
    const timeoutMs = timeoutSecs * 1000;
    const sleepsAt = this.#reportedAt + timeoutMs - MARGIN_MS;
    const warnFor = Math.min(WARNING_MS, timeoutMs / 4);
    if (now < sleepsAt - warnFor) return null;
    return Math.max(0, sleepsAt - now);
  }

  #report(now: number) {
    this.#reportedAt = now;
    this.#unreported = false;
  }
}

/** `ms` as a countdown, in minutes and seconds, as "1:45". */
export function countdown(ms: number): string {
  const secs = Math.ceil(ms / 1000);
  const ss = String(secs % 60).padStart(2, "0");
  return `${Math.floor(secs / 60)}:${ss}`;
}

/** An idle timeout of `secs`, in words, as "15 minutes". */
export function idleTimeout(secs: number): string {
  if (secs % 60 !== 0) return `${secs} seconds`;
  const minutes = secs / 60;
  return minutes === 1 ? "1 minute" : `${minutes} minutes`;
}
