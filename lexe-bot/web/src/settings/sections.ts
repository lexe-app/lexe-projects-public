/**
 * The sections of Settings, their addresses, and how its navbar lists them
 * and tells which subsection is in view.
 */

import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import type { IconName } from "../ui/icons";

/** A section, as its address names it. */
export type Section = "account" | "agent" | "homes" | "device" | "verification";

/** An entry of the navbar: a section, its icon and words. */
export type Entry = { section: Section; icon: IconName; label: string };

/** Every section, in order. */
const ENTRIES: Entry[] = [
  { section: "account", icon: "user", label: "Account" },
  { section: "agent", icon: "bot", label: "Agent" },
  { section: "homes", icon: "house", label: "Homes" },
  { section: "device", icon: "monitor", label: "This device" },
  { section: "verification", icon: "shield-check", label: "Verification" },
];

/** The id of Settings' button that adds an email, which a link focuses. */
export const ADD_EMAIL = "add-email";

export const SHARED_LINKS_TITLE = "shared-links-title";

/** The id of `section`'s title. */
export function sectionTitle(section: Section): string {
  return `${section}-title`;
}

/** The id of `home`'s name in Settings, for the sidebar's link to it. */
export function homeTitle(home: HomeView): string {
  return `home-${home.id}-title`;
}

/** The path of `section`'s page, or of Settings itself. */
export function settingsPath(section?: Section): string {
  return section ? `/settings/${section}` : "/settings";
}

/** The section whose page is at `path`, if one is. */
export function sectionAt(path: string): Section | undefined {
  return ENTRIES.find(({ section }) => settingsPath(section) === path)?.section;
}

/**
 * The sections there are, in order. Agent and Verification come once the
 * account's `settings` do.
 */
export function entries(settings: boolean): Entry[] {
  return ENTRIES.filter(
    ({ section }) =>
      settings || (section !== "agent" && section !== "verification"),
  );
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

/** How far a scroll may move the view, in pixels, and say nothing yet. */
const NUDGE = 24;

/**
 * A subsection the user went to, by its `heading`: the view is to be `scrolled`
 * that far for it, and has been as `nearest` to there as that, in pixels. Once
 * it gets there, `rest` is the heading that `inView` has in view there.
 */
export type Pin = {
  heading: HTMLElement;
  scrolled: number;
  nearest: number;
  rest?: HTMLElement;
};

/**
 * `pin`, if it stays marked with the view `scrolled` that far, and with the one
 * at `seen` of the page's `headings` in view by `inView`.
 *
 * On its way, it holds until the view is more than a nudge farther from where
 * it goes than it has been: the user has taken the page elsewhere. A smaller
 * scroll, such as the last of a trackpad's, doesn't stop it.
 *
 * Once there, it holds until the page, scrolled past a nudge, comes to mark that
 * heading by itself or leaves it behind: while `seen` is between `rest` and the
 * heading, short of the heading. So the mark never moves against the scroll.
 */
export function keepPin(
  pin: Pin,
  {
    scrolled,
    seen,
    headings,
  }: { scrolled: number; seen: number; headings: HTMLElement[] },
): Pin | null {
  const left = Math.abs(scrolled - pin.scrolled);
  if (!pin.rest) {
    if (left <= 1) return { ...pin, nearest: left, rest: headings[seen] };
    if (left > pin.nearest + NUDGE) return null;
    // A new one for each scroll, by which a stop on the way is told.
    return { ...pin, nearest: Math.min(left, pin.nearest) };
  }
  if (left <= NUDGE) return pin;
  const row = headings.indexOf(pin.heading);
  const rest = headings.indexOf(pin.rest);
  const coming =
    seen !== row &&
    Math.sign(seen - row) === Math.sign(rest - row) &&
    Math.abs(seen - row) <= Math.abs(rest - row);
  return coming ? pin : null;
}
