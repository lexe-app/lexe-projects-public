/** What the user set about themselves, as Settings shows it. */

import type { ChangeView } from "../../wasm/lexe_bot_wasm.js";
import { dayAndTime, time, weekdayAndTime } from "../lib/format";
import { count } from "./memory";

/** The id of the section's heading, which a chat's link focuses. */
export const ABOUT_TITLE = "about-title";

/** `zone`'s city, its region left out: `America/New_York` as `New York`. */
export function city(zone: string): string {
  return (
    zone.split("/").slice(1).reverse().join(", ").replaceAll("_", " ") || zone
  );
}

/**
 * What the clock of `zone`, which goes by `name`, says at `at` (unix ms):
 * `Central Time. It's Wednesday, 1:04 PM there.`; null if the browser
 * doesn't know `zone`.
 */
export function zoneClock(
  name: string,
  zone: string,
  at: number,
): string | null {
  const now = weekdayAndTime(at, zone);
  return now && `${name}. It's ${now} there.`;
}

/** `name` on one line, as the core keeps a name: each run of space one. */
export function oneLine(name: string): string {
  return name.trim().split(/\s+/).join(" ");
}

/** `name`'s length as the core counts a name's: in characters, on one line. */
export function nameLen(name: string): number {
  return [...oneLine(name)].length;
}

/** How much of a name of at most `max` characters `name` takes. */
export function nameCount(name: string, max: number) {
  return count(nameLen(name), max);
}

/**
 * When the agent changed `what` last, if it did: `Your agent changed the
 * name today at 3:12 PM.`
 */
export function agentChanged(
  what: "name" | "time zone",
  changed: ChangeView | null,
  now = Date.now(),
): string | null {
  if (changed?.by !== "agent") return null;
  const today =
    new Date(changed.at).toDateString() === new Date(now).toDateString();
  const at = today
    ? `today at ${time(changed.at)}`
    : `on ${dayAndTime(changed.at, { now })}`;
  return `Your agent changed the ${what} ${at}.`;
}
