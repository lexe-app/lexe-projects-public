/** What the sidebar shows, open or collapsed, apart from how it draws it. */

import type {
  ChatSummary,
  CreditsView,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { chatMarker } from "../chat/run";
import type { IconName } from "../ui/icons";
import { homeAsks, sidebarStatus } from "./homes";

/** A link to one of the account's pages. */
export interface NavLink {
  href: string;
  icon: IconName;
  label: string;
  /** Whether its page shows. */
  current: boolean;
}

/** What a button of the strip expands the sidebar for. */
export type StripTarget = "toggle" | "search" | { home: string };

/**
 * A mark on a button of the strip, and the words it stands for, which are
 * those of the open sidebar.
 */
export interface Mark {
  /**
   * For the chats: `you` while one waits for the user, `new` for a reply not
   * seen yet. For a home: `online`; `off` while it runs nothing; `asks`,
   * `warn` or `bad` where it asks something of the user or went wrong, as
   * its pill's tone has it. For either, `busy` for work under way.
   */
  kind: "you" | "new" | "busy" | "online" | "off" | "asks" | "warn" | "bad";
  words: string;
}

/**
 * What the list of `chats` has to say while it is out of sight, the most
 * pressing first. A chat that only waits for its home says nothing, as that
 * may take days and asks nothing of the user.
 */
export function chatsMark(
  chats: Pick<ChatSummary, "pending" | "run" | "unread">[],
): Mark | null {
  const markers = chats.map(chatMarker);
  if (markers.includes("you")) return { kind: "you", words: "Waiting for you" };
  if (chats.some((chat) => chat.unread)) {
    return { kind: "new", words: "New reply" };
  }
  if (markers.includes("working")) return { kind: "busy", words: "Working" };
  return null;
}

/**
 * `home`'s state, and what it asks of the user if its state doesn't say so.
 * `failure` says which check its host failed, if it did.
 */
export function homeMark(
  home: HomeView,
  credits: CreditsView | null,
  failure: string | null,
): Mark {
  const { label, tone } = sidebarStatus(home, credits);
  const asks = homeAsks(home, credits);
  const words = [label];
  if (asks && asks.label !== label) words.push(asks.label);
  if (failure) words.push(failure);

  let kind = restingKind(home);
  if (asks) kind = asks.tone === "warn" ? "warn" : "asks";
  if (failure || tone === "bad" || asks?.tone === "bad") kind = "bad";
  return { kind, words: words.join(", ") };
}

/** The mark of a `home` that asks nothing of the user. */
function restingKind({ state }: HomeView): Mark["kind"] {
  switch (state.kind) {
    case "waking":
    case "connecting":
    // With a code being checked: without one, it asks for it.
    case "unpaired":
      return "busy";
    case "online":
      return state.computer === "starting" ? "busy" : "online";
    default:
      return "off";
  }
}
