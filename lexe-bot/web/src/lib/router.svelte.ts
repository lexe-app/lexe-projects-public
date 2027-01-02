/**
 * A minimal History API router: the current path, query and fragment, where
 * the current entry was opened from, routes and `navigate`.
 */

import { type Section, sectionAt } from "../settings/sections";

export type Route =
  /** A chat, or a new one. */
  | { page: "chat"; chat: string | null }
  /** Settings, optionally focused on a card by its old section URL. */
  | { page: "settings"; section: Section | null }
  | { page: "routines" }
  /** Every bot, with its routines, and the routines in no bot. */
  | { page: "bots" }
  /** Chat `chat`'s page as a bot. */
  | { page: "bot"; chat: string }
  /** A place in a home's files. */
  | ({ page: "files" } & FilesPlace)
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
  /**
   * A code mail's link, the code in the fragment: for the app if `app`, else
   * for the tab that waits.
   */
  | { page: "code"; app: boolean }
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
  /** Entries for testing, which five clicks on Settings' version open. */
  | { page: "debug" }
  | { page: "not_found" };

/**
 * A place in a home's files, where new chats go if `home` is null: the
 * folder at `path`, on page `pageNumber` of its list, from 1, and the file at
 * `file`, if one is open; or if `trash`, the home's Trash in the folder's
 * place, over which no file is open.
 */
export type FilesPlace = {
  home: string | null;
  path: string;
  file: string | null;
  pageNumber: number;
  trash: boolean;
};

const PAGES: Record<string, Route> = {
  "/": { page: "chat", chat: null },
  "/settings": { page: "settings", section: null },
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
  "/code": { page: "code", app: false },
  "/code/app": { page: "code", app: true },
  "/checkout/done": { page: "checkout_done" },
  "/connect/nwc/return": { page: "wallet_return" },
  "/add": { page: "add" },
  "/harness": { page: "harness" },
  "/debug": { page: "debug" },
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
  const section = sectionAt(trimmed);
  if (section) return { page: "settings", section };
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
 * to open it at, in the fragment, which stays off the server. An incognito
 * chat's is a new chat's, and names neither.
 */
export function chatPath(chat: string | null, block?: string | null): string {
  if (chat && tokenOf(chat)) return "/";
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
 * The place of `home`'s folder at `path`, or else that of the home where new
 * chats go, on page `pageNumber` of its list, with the file at `file` open.
 */
export function folderPlace(
  home: string | null,
  path = "",
  file: string | null = null,
  pageNumber = 1,
): FilesPlace {
  return { home, path, file, pageNumber, trash: false };
}

/** The path of `place`. */
export function placePath(place: FilesPlace): string {
  const { home, path, file, pageNumber, trash } = place;
  return trash
    ? trashPath(home, path, pageNumber)
    : filesPath(home, path, file, pageNumber);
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

/**
 * The incognito chats that showed since the page loaded, by the token that
 * names each in its entries' state. The browser keeps an entry's address and
 * state, and may restore them, so a chat's id is in neither, and a token names
 * nothing once its chat ends or the page reloads.
 */
const incognitoChats = new Map<string, string>();
let tokens = 0;

/** The token that names incognito chat `chat`, if it showed. */
function tokenOf(chat: string): string | undefined {
  for (const [token, id] of incognitoChats) if (id === chat) return token;
}

/** The token that names incognito chat `chat`, a new one at first. */
function nameIncognito(chat: string): string {
  const known = tokenOf(chat);
  if (known) return known;
  const token = `${performance.timeOrigin}/${++tokens}`;
  incognitoChats.set(token, chat);
  return token;
}

/**
 * The incognito chat that an entry's state, `{ shows }`, names, if any. The
 * key doesn't say what kind of chat it was.
 */
function incognitoOf(state: unknown): string | null {
  const token =
    typeof state === "object" && state !== null && "shows" in state
      ? state.shows
      : null;
  return typeof token === "string" ? (incognitoChats.get(token) ?? null) : null;
}

/** Forgets incognito chat `chat`, which ended, so that no entry shows it. */
export function forgetIncognito(chat: string): void {
  const token = tokenOf(chat);
  if (!token) return;
  incognitoChats.delete(token);
  if (router.incognito === chat) router.incognito = null;
}

/** The state of the entry that shows, without a pane's step. */
function shownState(): { back: string | null; shows?: string } {
  const { back, incognito } = router;
  return incognito ? { back, shows: nameIncognito(incognito) } : { back };
}

/**
 * The route that shows: the address's, or the incognito chat's that the
 * entry shows at a new chat's address.
 */
export function shownRoute(): Route {
  const route = parseRoute(router.path, router.search);
  return route.page === "chat" && !route.chat && router.incognito
    ? { page: "chat", chat: router.incognito }
    : route;
}

/**
 * What a pane over the page shows: the page that the file at `path` on
 * `home` holds, or the tabs of the chat it covers.
 */
export type PaneContent =
  | { kind: "page"; home: string; path: string }
  | { kind: "tabs" };

/** Only a click supplies a file. Forward can repeat it within this tab. */
type Viewer = {
  content: PaneContent;
  account: string;
  chat: string | null;
  step: string;
  href: string;
  under: string;
  open: boolean;
};

let last = $state<Viewer | null>(null);
let opened = 0;

/**
 * A viewer adds one step, at the same address. Other content takes its
 * place.
 */
export function openPane(content: PaneContent, account: string): void {
  const route = shownRoute();
  const chat = route.page === "chat" ? route.chat : null;
  const step = `${performance.timeOrigin}/${++opened}`;
  const state = { ...history.state, page: step };
  const under = router.viewer?.under ?? location.href;
  const url = new URL(under);

  if (router.viewer) history.replaceState(state, "", url);
  else history.pushState(state, "", url);
  last = { content, account, chat, step, href: url.href, under, open: true };
}

/** Forget a pane even after Back, so Forward can't reopen it. */
export function forgetPane(): void {
  if (router.viewer) {
    history.replaceState(shownState(), "", router.viewer.under);
  }
  last = null;
}

/** Discard the fragment that addresses once named a chat's page by. */
function fragment(): string {
  if (
    location.pathname.startsWith("/chat/") &&
    location.hash.startsWith("#page=")
  ) {
    history.replaceState(
      { back: backOf(history.state) },
      "",
      location.pathname + location.search,
    );
    return "";
  }
  return location.hash;
}

export const router = $state({
  path: location.pathname,
  search: location.search,
  hash: fragment(),
  get viewer(): Viewer | null {
    return last?.open ? last : null;
  },
  get lastViewer(): Viewer | null {
    return last;
  },
  /** The in-app path the current entry was opened from, if it says. */
  back: backOf(history.state),
  /** The incognito chat that the current entry shows, at "/", if any. */
  incognito: null as string | null,
});

function follow() {
  router.path = location.pathname;
  router.search = location.search;
  router.hash = fragment();
  router.back = backOf(history.state);
  router.incognito = incognitoOf(history.state);
}

/** Asks whether the page may go, before it does. */
let guard: (() => Promise<boolean>) | null = null;

/** Has `ask` asked before each move to another address, until unset. */
export function guardLeaving(ask: (() => Promise<boolean>) | null): void {
  guard = ask;
}

window.addEventListener("popstate", (e) => {
  if (guard && !router.viewer) {
    // The browser has moved already: put the page's entry back, then ask.
    const url = router.path + router.search + router.hash;
    if (location.pathname + location.search !== router.path + router.search) {
      e.stopImmediatePropagation();
      history.pushState(shownState(), "", url);
      // Over a question that is open, Back only answers it, to stay: a
      // second one is never asked on top. The panel beside a chat is no
      // question.
      const asked = document.querySelectorAll<HTMLDialogElement>(
        "dialog[open]:not(.page-dialog)",
      );
      if (asked.length) {
        for (const dialog of asked) dialog.close();
        return;
      }
      guard().then((leave) => {
        if (!leave) return;
        guard = null;
        history.back();
      });
      return;
    }
  }
  // A viewer step leaves the route alone. Other dialogs still hear Back.
  if (last) {
    const here =
      location.href === last.href && history.state?.page === last.step;
    const under =
      location.href === last.under &&
      incognitoOf(history.state) === router.incognito;
    if (here || (router.viewer && under)) {
      last.open = here;
      return;
    }
    last = null;
  }
  // A link to a fragment of the page, as to skip to its content, adds an entry
  // with no state, which still shows the incognito chat.
  if (router.incognito && history.state === null) {
    const { pathname, hash } = location;
    if (pathname === router.path && hash) {
      history.replaceState(shownState(), "");
    }
  }
  follow();
});

/**
 * Goes to `path`, with any query and fragment, without a page load: a new
 * history entry, opened from the in-app path `back` if given; or in place of
 * the current one if `replace`; or, if `path` is already current but for its
 * fragment, the current one still, which keeps where it was opened from. At
 * "/", the entry shows the incognito chat `incognito` if given, else a new
 * chat.
 */
export function navigate(
  path: string,
  {
    replace = false,
    back,
    incognito = null,
  }: { replace?: boolean; back?: string; incognito?: string | null } = {},
): void {
  const [where] = path.split("#");
  const current =
    where === location.pathname + location.search &&
    incognito === router.incognito;
  if (guard && !current) {
    guard().then((leave) => {
      if (!leave) return;
      guard = null;
      navigate(path, { replace, back, incognito });
    });
    return;
  }
  if (current) {
    if (router.viewer) {
      // A jump in this chat leaves the page in place.
      router.hash = path.slice(where.length);
      return;
    }
    history.replaceState(history.state, "", path);
  } else {
    const from = back && !replace ? { back } : null;
    const state = incognito
      ? { ...from, shows: nameIncognito(incognito) }
      : from;
    if (replace || router.viewer) history.replaceState(state, "", path);
    else history.pushState(state, "", path);
    last = null;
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
  if (!router.viewer) {
    history.replaceState(
      history.state,
      "",
      location.pathname + location.search,
    );
  }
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
