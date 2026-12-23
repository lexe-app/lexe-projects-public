/** The sections of Settings, as its nav lists them, and which is in view. */

import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { homeIcon } from "../main/homes";
import type { IconName } from "../ui/icons";

/**
 * An entry of the nav: the id of the heading it focuses, or of a section
 * without one, its icon and words, and the entries under it: Homes' for each
 * home, and another section's for each of its cards, where they have titles.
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

/** Which of the sections and cards that come and go the page shows. */
export type Shown = {
  /** About you, Agent and Verification, once the account's settings come. */
  settings: boolean;
  /** "While you're away", in Agent, while it has a line. */
  away: boolean;
  /** Notifications, where the browser has them. */
  notifications: boolean;
};

/** The nav's entries, in the page's order. */
export function entries(shown: Shown, homes: HomeView[]): Entry[] {
  const homeEntries = homes.map((home) => ({
    id: homeTitle(home),
    icon: homeIcon(home),
    label: home.name,
  }));
  const only = (when: boolean, ...list: Entry[]) => (when ? list : []);
  return [
    {
      id: "sign-in-title",
      icon: "log-in",
      label: "Sign-in",
      under: [
        { id: "account-title", icon: "id-card", label: "Account number" },
        { id: "email-title", icon: "mail", label: "Email" },
        { id: "password-title", icon: "lock", label: "Password" },
        { id: "recovery-title", icon: "key", label: "Recovery code" },
      ],
    },
    ...only(
      shown.settings,
      { id: "about-title", icon: "user", label: "About you" },
      {
        id: "agent-title",
        icon: "bot",
        label: "Agent",
        under: [
          { id: "model-title", icon: "zap", label: "Model for new chats" },
          { id: "approvals-title", icon: "check", label: "Approvals" },
          ...only(shown.away, {
            id: "away-title",
            icon: "clock",
            label: "While you're away",
          }),
          { id: "memory-title", icon: "bookmark", label: "Memory" },
        ],
      },
    ),
    { id: "homes-title", icon: "house", label: "Homes", under: homeEntries },
    ...only(shown.settings, {
      id: "verification-title",
      icon: "shield-check",
      label: "Verification",
    }),
    {
      id: "device-title",
      icon: "monitor",
      label: "This device",
      under: [
        { id: "appearance-title", icon: "eye", label: "Appearance" },
        ...only(shown.notifications, {
          id: "notifications-title",
          icon: "bell",
          label: "Notifications",
        }),
        { id: "copies-title", icon: "file", label: "Copies of files" },
        { id: "lock-title", icon: "log-out", label: "Lock and sign out" },
      ],
    },
    { id: "delete-account", icon: "trash", label: "Delete account" },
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
