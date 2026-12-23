/**
 * A minimal History API router: the current path, query and fragment, where
 * the current entry was opened from, routes and `navigate`.
 */

export type Route =
  /** A chat, or a new one. */
  | { page: "chat"; chat: string | null }
  | { page: "settings" }
  | { page: "routines" }
  /** Every bot, with its routines, and the routines in no bot. */
  | { page: "bots" }
  /** Chat `chat`'s page as a bot. */
  | { page: "bot"; chat: string }
  /**
   * A home's files, where new chats go if `home` is null: the folder at
   * `path`, on page `pageNumber` of its list, from 1, and the file at
   * `file`, if one is open; or if `trash`, the home's Trash in the folder's
   * place, over which no file is open.
   */
  | {
      page: "files";
      home: string | null;
      path: string;
      file: string | null;
      pageNumber: number;
      trash: boolean;
    }
  | { page: "credits" }
  | { page: "sign_up" }
  | { page: "sign_in" }
  | { page: "recover" }
  /** Asks for the mail whose link resets an account. */
  | { page: "ask_reset" }
  /**
   * A mailed link's page, the token in the fragment, which either link's
   * address opens: the link's purpose decides what it shows.
   */
  | { page: "reset" }
  | { page: "renewal" }
  /** Asks to join the waiting list for an invite. */
  | { page: "waitlist" }
  /** A waiting list mail's link, the token in the fragment. */
  | { page: "waitlist_confirm" }
  | { page: "waitlist_leave" }
  /** A code mail's link, the code in the fragment, for the tab that waits. */
  | { page: "code" }
  /** Where Stripe sends the user back to, with no account open. */
  | { page: "checkout_done" }
  /** Where an NWC wallet's page sends the user back to, approved or not. */
  | { page: "wallet_return" }
  /**
   * Adds a computer by the link that `lexebot login` shows, whose secret is
   * in the fragment.
   */
  | { page: "add" }
  /** A long chat of generated blocks, for measuring the list. */
  | { page: "harness" }
  | { page: "not_found" };

const PAGES: Record<string, Route> = {
  "/": { page: "chat", chat: null },
  "/settings": { page: "settings" },
  "/routines": { page: "routines" },
  "/bots": { page: "bots" },
  "/credits": { page: "credits" },
  "/sign-up": { page: "sign_up" },
  "/sign-in": { page: "sign_in" },
  "/recover": { page: "recover" },
  "/recover/email": { page: "ask_reset" },
  "/reset": { page: "reset" },
  "/renewal": { page: "renewal" },
  "/waitlist": { page: "waitlist" },
  "/waitlist/confirm": { page: "waitlist_confirm" },
  "/waitlist/leave": { page: "waitlist_leave" },
  "/code": { page: "code" },
  "/checkout/done": { page: "checkout_done" },
  "/connect/nwc/return": { page: "wallet_return" },
  "/add": { page: "add" },
  "/harness": { page: "harness" },
};

/**
 * The route `path` names, with its query, `search`; a trailing slash doesn't
 * matter.
 */
export function parseRoute(path: string, search = ""): Route {
  const trimmed = path.replace(/\/+$/, "") || "/";
  const chat = /^\/chat\/([0-9a-f]+)$/.exec(trimmed);
  if (chat) return { page: "chat", chat: chat[1] };
  const bot = /^\/bot\/([0-9a-f]+)$/.exec(trimmed);
  if (bot) return { page: "bot", chat: bot[1] };
  const files = /^\/files(?:\/([0-9a-f]+))?$/.exec(trimmed);
  if (files) {
    const query = new URLSearchParams(search);
    const path = query.get("path") ?? "";
    const trash = query.has("trash");
    const file = trash ? null : query.get("file");
    // A whole number of 1 or more, else the first page.
    const page = query.get("page") ?? "";
    const pageNumber = /^[1-9]\d*$/.test(page) ? Number(page) : 1;
    return {
      page: "files",
      home: files[1] ?? null,
      path,
      file,
      pageNumber,
      trash,
    };
  }
  return PAGES[trimmed] ?? { page: "not_found" };
}

/**
 * The path of chat `chat`, or of a new chat; with `block`, the key of a block
 * to open it at, in the fragment, which stays off the server.
 */
export function chatPath(chat: string | null, block?: string | null): string {
  const path = chat ? `/chat/${chat}` : "/";
  return block ? `${path}#${encodeURIComponent(block)}` : path;
}

/** The path of chat `chat`'s page as a bot. */
export function botPath(chat: string): string {
  return `/bot/${chat}`;
}

/**
 * The path of `home`'s files, or else of where new chats go: the folder at
 * `path`, on page `pageNumber` of its list, with the file at `file` open.
 */
export function filesPath(
  home: string | null,
  path = "",
  file: string | null = null,
  pageNumber = 1,
): string {
  const query = new URLSearchParams();
  if (path) query.set("path", path);
  if (file) query.set("file", file);
  if (pageNumber > 1) query.set("page", `${pageNumber}`);
  // A query may hold a `/` or `~` as it is, which reads better.
  const search = query.toString().replace(/%2F|%7E/g, decodeURIComponent);
  return `/files${home ? `/${home}` : ""}${search ? `?${search}` : ""}`;
}

/**
 * The path of `home`'s Trash, or else that of the home where new chats go,
 * shown in the place of the folder at `path`, whose page `pageNumber` its
 * way back goes to.
 */
export function trashPath(
  home: string | null,
  path = "",
  pageNumber = 1,
): string {
  const folder = filesPath(home, path, null, pageNumber);
  return `${folder}${folder.includes("?") ? "&" : "?"}trash`;
}

/**
 * The in-app path that an entry's state, `{ back }`, says it was opened
 * from; null for any other state, or for a path that leads off the app.
 */
function backOf(state: unknown): string | null {
  const back =
    typeof state === "object" && state !== null && "back" in state
      ? state.back
      : null;
  // A second `/` or `\` leads off the app: browsers read the two alike.
  return typeof back === "string" && /^\/(?![/\\])/.test(back) ? back : null;
}

export const router = $state({
  path: location.pathname,
  search: location.search,
  hash: location.hash,
  /** The in-app path the current entry was opened from, if it says. */
  back: backOf(history.state),
});

function follow() {
  router.path = location.pathname;
  router.search = location.search;
  router.hash = location.hash;
  router.back = backOf(history.state);
}

window.addEventListener("popstate", follow);

/**
 * Goes to `path`, with any query and fragment, without a page load: a new
 * history entry, opened from the in-app path `back` if given; or in place of
 * the current one if `replace`; or, if `path` is already current but for its
 * fragment, the current one still, which keeps where it was opened from.
 */
export function navigate(
  path: string,
  { replace = false, back }: { replace?: boolean; back?: string } = {},
): void {
  const [where] = path.split("#");
  if (where === location.pathname + location.search) {
    history.replaceState(history.state, "", path);
  } else if (replace) {
    history.replaceState(null, "", path);
  } else {
    history.pushState(back ? { back } : null, "", path);
  }
  follow();
}

/**
 * The fragment, decoded, which this takes from the address so that a reload
 * or a move through history doesn't act on it again; "" for none.
 */
export function takeFragment(): string {
  const fragment = router.hash.slice(1);
  if (!fragment) return "";
  history.replaceState(history.state, "", location.pathname + location.search);
  router.hash = "";
  try {
    return decodeURIComponent(fragment);
  } catch {
    return fragment;
  }
}

/** Whether `e` is a plain click: the main button, without a modifier key. */
export function plainClick(e: MouseEvent): boolean {
  return e.button === 0 && !(e.metaKey || e.ctrlKey || e.shiftKey || e.altKey);
}

/**
 * Follows an in-app link without a page load, as opened from the in-app path
 * `back` if given, unless a modifier key asks for a new tab. Returns whether
 * it did.
 */
export function followLink(
  e: MouseEvent,
  path: string,
  back?: string,
): boolean {
  if (!plainClick(e)) return false;
  e.preventDefault();
  navigate(path, { back });
  return true;
}
