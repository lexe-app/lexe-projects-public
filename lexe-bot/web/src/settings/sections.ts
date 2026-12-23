/** The sections of Settings, as its nav lists them, and which is in view. */

import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import type { IconName } from "../ui/icons";

/** An entry of the nav: its section's heading's id, its icon and words. */
export type Entry = { id: string; icon: IconName; label: string };

/** The id of Settings' button that adds an email, which a link focuses. */
export const ADD_EMAIL = "add-email";

/** The id of `home`'s name in Settings, for the sidebar's link to it. */
export function homeTitle(home: HomeView): string {
  return `home-${home.id}-title`;
}

/**
 * The nav's entries, in the page's order. Agent and Verification come once
 * the account's `settings` do.
 */
export function entries(settings: boolean): Entry[] {
  const only = (when: boolean, entry: Entry) => (when ? [entry] : []);
  return [
    { id: "account-title", icon: "user", label: "Account" },
    ...only(settings, { id: "agent-title", icon: "bot", label: "Agent" }),
    { id: "homes-title", icon: "house", label: "Homes" },
    { id: "device-title", icon: "monitor", label: "This device" },
    ...only(settings, {
      id: "verification-title",
      icon: "shield-check",
      label: "Verification",
    }),
  ];
}

/** A scrolling box: how far down it is, its height, and its content's. */
export type View = { scrolled: number; height: number; content: number };

/**
 * Which of the places at `tops`, in pixels below the top of `view`, is in
 * view: the first whose top is in the view's first quarter, else the last
 * above it, else the first. Over the last of the scrolling, as much as the
 * view is high, the quarter moves down the view to its end: the last places
 * are too short to rise to the top, and so each has its turn, the last at
 * the end.
 */
export function inView(tops: number[], view: View): number {
  const { scrolled, height, content } = view;
  const room = Math.max(content - height, 0);
  const span = Math.min(room, height);
  // Where the quarter begins: the view's top, until the last `span` of
  // scrolling takes it to the view's end.
  const line =
    span > 0 ? (height * Math.max(scrolled - (room - span), 0)) / span : 0;
  // A heading a click brought to the top may sit a fraction above it.
  const first = tops.findIndex((top) => top >= line - 1);
  if (first >= 0 && tops[first] <= line + height / 4) return first;
  return Math.max(
    tops.findLastIndex((top) => top < line),
    0,
  );
}

/**
 * An entry the user went to, which is in view until they scroll: the view
 * `scrolled` that far for it, and whether it got `there`.
 */
export type Pin = { id: string; scrolled: number; there: boolean };

/**
 * `pin`, once the view is `scrolled` so far: kept on the way to where it went
 * and once there, and dropped when the view moves on.
 */
export function keepPin(pin: Pin, scrolled: number): Pin | null {
  const there = Math.abs(scrolled - pin.scrolled) <= 1;
  if (pin.there) return there ? pin : null;
  return there ? { ...pin, there } : pin;
}
