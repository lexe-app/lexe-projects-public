/**
 * The deadline a newer release sets a desktop left awake on an older one:
 * the fleet puts it to sleep then, so that it wakes on the newer
 * (`sleeps_at`).
 */

import type { Timestamp } from "../api";
import { date, time } from "../format";

/**
 * How often a page with the desktop awake looks at it again, for a deadline
 * that a release since gives it.
 */
export const AWAKE_POLL_MS = 60_000;

/** How long before the deadline the notice becomes an alert. */
export const SOON_SECS = 10 * 60;

export interface SleepNotice {
  text: string;
  /** Within `SOON_SECS` of the deadline: an alert to save work now. */
  soon: boolean;
}

/** What the page says of the deadline `sleepsAt` as of `now`, if any. */
export function sleepNotice(
  sleepsAt: Timestamp | undefined,
  now: Timestamp,
): SleepNotice | null {
  if (sleepsAt === undefined) return null;
  if (sleepsAt - now > SOON_SECS) {
    const text = `A newer release of lexe.cloud is out. Your desktop moves to it the next time it sleeps and wakes, and will be put to sleep for that on ${date(sleepsAt)} if it is still awake. Programs left open are closed then.`;
    return { text, soon: false };
  }
  const text = `Your desktop will be put to sleep at ${time(sleepsAt)} to move to a newer release of lexe.cloud. Save your work now. You can wake it again right after.`;
  return { text, soon: true };
}
