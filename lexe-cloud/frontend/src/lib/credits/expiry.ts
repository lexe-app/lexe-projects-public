/**
 * What the page says of the desktop's disk once the credit has run out:
 * when it is deleted, or when it was (`Credits.disk_expiry`).
 */

import type { Timestamp } from "../api";
import type { DiskExpiry } from "./api";

/** How dates are written: in the user's own locale and time zone. */
export interface DateStyle {
  locale?: string;
  timeZone?: string;
}

/** What the page says of `expiry`, as of `now`. */
export function expiryNotice(
  expiry: DiskExpiry,
  now: Timestamp,
  style: DateStyle = {},
): string {
  const on = (secs: Timestamp) => day(secs, now, style);
  if (expiry.kind === "due") {
    return `Your credit ran out on ${on(expiry.ran_out_at)}. Your desktop's disk and everything on it will be deleted on ${on(expiry.deletes_at)} unless you add credit first.`;
  }
  const days = expiry.days === 1 ? "1 day" : `${expiry.days} days`;
  return `Your desktop's disk was deleted on ${on(expiry.deleted_at)}, ${days} after your credit ran out. Your account and its history are kept. Your desktop will start empty the next time you open it.`;
}

/** The day of `secs`, as "26 November", with its year unless it is now's. */
export function day(
  secs: Timestamp,
  now: Timestamp,
  { locale, timeZone }: DateStyle = {},
): string {
  const year = (secs: Timestamp) =>
    new Date(secs * 1000).toLocaleDateString(locale, {
      year: "numeric",
      timeZone,
    });
  return new Date(secs * 1000).toLocaleDateString(locale, {
    day: "numeric",
    month: "long",
    year: year(secs) === year(now) ? undefined : "numeric",
    timeZone,
  });
}
