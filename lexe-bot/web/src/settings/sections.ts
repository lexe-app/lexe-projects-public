/** The sections of Settings, as its nav lists them, and which is in view. */

import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { homeIcon } from "../main/homes";
import type { IconName } from "../ui/icons";

/**
 * An entry of the nav: the id of the heading it focuses, or of a section
 * without one, its icon and words, and the entries under it: Sign-in's for
 * each of its cards, Homes' for each home.
 */
export type Entry = {
  id: string;
  icon: IconName;
  label: string;
  under?: Entry[];
};

/** The id of Settings' button that adds an email, which a link focuses. */
export const ADD_EMAIL = "add-email";

/** The id of `home`'s name in Settings, for the nav's entry for it. */
export function homeTitle(home: HomeView): string {
  return `home-${home.id}-title`;
}

/**
 * The nav's entries, in the page's order. About you, Agent and Verification
 * show once the account's `settings` have come.
 */
export function entries(settings: boolean, homes: HomeView[]): Entry[] {
  const homeEntries = homes.map((home) => ({
    id: homeTitle(home),
    icon: homeIcon(home),
    label: home.name,
  }));
  const withSettings = (...list: Entry[]) => (settings ? list : []);
  return [
    {
      id: "sign-in-title",
      icon: "log-in",
      label: "Sign-in",
      under: [
        { id: "account-title", icon: "id-card", label: "Account number" },
        { id: "password-title", icon: "lock", label: "Password" },
        { id: "recovery-title", icon: "key", label: "Recovery code" },
      ],
    },
    ...withSettings(
      { id: "about-title", icon: "user", label: "About you" },
      { id: "agent-title", icon: "bot", label: "Agent" },
    ),
    { id: "homes-title", icon: "house", label: "Homes", under: homeEntries },
    ...withSettings({
      id: "verification-title",
      icon: "shield-check",
      label: "Verification",
    }),
    { id: "device-title", icon: "monitor", label: "This device" },
    { id: "delete-account", icon: "trash", label: "Delete account" },
  ];
}

/** A scrolling box: how far down it is, its height, and its content's. */
export type View = { scrolled: number; height: number; content: number };

/**
 * Which of the places at `tops`, in pixels below the top of `view`, is in
 * view: the last whose top has risen to a quarter of the way down, else the
 * first. The last places are too short to rise that far, so once the view is
 * scrolled to its end, it is the last.
 */
export function inView(tops: number[], view: View): number {
  const { scrolled, height, content } = view;
  if (scrolled > 0 && scrolled + height >= content - 1) return tops.length - 1;
  return Math.max(
    tops.findLastIndex((top) => top <= height / 4),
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
