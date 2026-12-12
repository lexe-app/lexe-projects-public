/**
 * What the pages say of a desktop's wake: while it wakes, whether its host
 * is still starting or attaching its disk, and once it is asleep again
 * after a wake that got no host, why.
 */

import type { Desktop } from "../api";

/** What the waking `desktop`'s host is doing. */
export function wakingText(desktop: Desktop): string {
  return desktop.placement?.host_ready
    ? "Its host is up and attaching your disk."
    : "Starting a host for your desktop, which takes about a minute.";
}

/** Why the asleep `desktop`'s last wake failed, if it did. */
export function wakeFailureText(desktop: Desktop): string | null {
  switch (desktop.wake_failure) {
    case undefined:
      return null;
    case "no_capacity":
      return "Its last wake failed: no host was free. Wake it again in a few minutes.";
    default:
      return "Its last wake failed: the host started for it didn't come up. Wake it again to try another.";
  }
}
