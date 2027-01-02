/**
 * The views the core last gave, which every screen renders, and the one way
 * to send it intents. The core holds all state; this holds only its latest
 * updates, and keeps the address bar on the open chat.
 */

import { SvelteSet } from "svelte/reactivity";
import type {
  AttachmentView,
  BotsView,
  ChatSummary,
  ChatView,
  Client,
  CreditHistoryView,
  CreditsView,
  ErrorView,
  HomeView,
  Intent,
  ModelView,
  RoutineView,
  SearchView,
  SessionView,
  SettingsView,
  Update,
} from "../../wasm/lexe_bot_wasm.js";
import {
  dismissSignIn,
  followSignIn,
  forgetSignIns,
} from "../connections/signInTabs";
import { toast } from "../ui/toast.svelte";
import { announce, announceChanges } from "./announce.svelte";
import { applyBlocks, type BlockList, NO_BLOCKS, openChat } from "./blocks";
import { type DemoAction, type DemoPlayback, demoBuild } from "./demo";
import {
  chatPath,
  forgetIncognito,
  navigate,
  router,
  shownRoute,
} from "./router.svelte";

export const DEMO_REPLY = "This is a demo. Sign up to ask your own.";

class Views {
  /** Null until the core's first update. */
  session = $state.raw<SessionView | null>(null);
  chats = $state.raw<ChatSummary[]>([]);
  chat = $state.raw<ChatView | null>(null);
  blocks = $state.raw<BlockList>(NO_BLOCKS);
  homes = $state.raw<HomeView[]>([]);
  /** Homes whose current Files result the user dismissed. */
  readonly dismissedShares = new SvelteSet<string>();
  // A session update can precede its homes. Don't reuse the previous
  // account's sign-in controls while waiting for the new snapshot.
  signInSession = $state<symbol | null>(Symbol());
  credits = $state.raw<CreditsView | null>(null);
  /** Null until `open_credits`. */
  creditHistory = $state.raw<CreditHistoryView | null>(null);
  models = $state.raw<ModelView[]>([]);
  /** Null until unlocked. */
  settings = $state.raw<SettingsView | null>(null);
  routines = $state.raw<RoutineView[]>([]);
  /** Null until unlocked. */
  bots = $state.raw<BotsView | null>(null);
  search = $state.raw<SearchView>({ kind: "off" });
  /**
   * A message for a composer to take once, its chat's or a new chat's (`chat`
   * null): a rewound message's, or a refused send's (`unsent`), which it
   * takes only while empty.
   */
  composer = $state.raw<{
    chat: string | null;
    text: string;
    attachments: AttachmentView[];
    unsent: boolean;
  } | null>(null);
  demoReplyPath = $state<string | null>(null);
  demoPlayback = $state.raw<DemoPlayback | null>(null);
  /** How the last `change_password` ended, for Settings to take once. */
  passwordChanged = $state.raw<{ error: ErrorView | null } | null>(null);
}

export const views = new Views();

/** Stable until the account or home changes. */
export function signInOwner(readHome: () => string) {
  const home = $derived(readHome());
  const present = $derived(views.homes.some((h) => h.id === home));
  const owner = $derived(views.signInSession && present ? { home } : null);
  return () => owner;
}

let client: Client | undefined;
/** The first client connected, for those that wait for one. */
const first = Promise.withResolvers<Client>();

/** Starts rendering `connected`'s updates. */
export function connect(connected: Client): (() => void) | undefined {
  client = connected;
  first.resolve(connected);
  client.subscribe(apply);
  if (!demoBuild) return;

  views.demoPlayback = null;
  const subscription = client.subscribeDemo((playback) => {
    if (client === connected) views.demoPlayback = playback;
  });
  return () => {
    subscription.close();
    subscription.free();
    if (client === connected) views.demoPlayback = null;
  };
}

/**
 * The client, once connected, for its calls that answer with a promise
 * rather than in the views: those of a mailed link, those that attach and
 * download a message's files, those that move and change a home's files, and
 * the one that reports a reply.
 */
export function connected(): Promise<Client> {
  return client ? Promise.resolve(client) : first.promise;
}

export function showDemoReply(): void {
  views.demoReplyPath = router.path;
  announce(DEMO_REPLY);
}

export function controlDemo(chat: string, action: DemoAction): void {
  if (demoBuild) client?.demoControl(chat, action);
}

/**
 * Where the core's next error goes in place of a toast: to the form that
 * sent the last intent, which shows its refusal in place, until `taken`.
 */
let refusal: ((error: ErrorView) => void) | null = null;

/**
 * Sends the core what the user did. If it refuses, its error goes to
 * `refused`, where given, until `taken`.
 */
export function dispatch(
  intent: Intent,
  refused?: (error: ErrorView) => void,
): void {
  if (demoBuild) {
    switch (intent.kind) {
      case "send":
      case "send_from_opening":
      case "edit":
      case "continue":
      case "regenerate":
        showDemoReply();
        return;
    }
  }

  // Dismissal can't be refused. Retire its own tab and refusal immediately,
  // even if the core already queued an Open for it.
  if (intent.kind === "dismiss_connection") dismissSignIn(intent.home);
  else refusal = refused ?? null;
  try {
    client?.dispatch(intent);
  } catch (e) {
    if (
      refused &&
      (intent.kind === "connect" || intent.kind === "connect_connector")
    ) {
      refused({ kind: "other", message: "Something went wrong. Try again." });
      return;
    }
    // Only a malformed intent throws: a bug here, not the user's doing. Some
    // intents carry a password, so only the kind is logged, and for a search
    // not even the error, which could quote its query.
    if (intent.kind === "search") console.error("Intent refused", intent.kind);
    else console.error("Intent refused", intent.kind, e);
    toast({ message: "Something went wrong. Try again.", tone: "error" });
  }
}

/** A different home's newer intent may still be waiting for its answer. */
export function taken(refused: (error: ErrorView) => void): void {
  if (refusal === refused) refusal = null;
}

/** Changes the account's `settings` by `change`, the rest as they are. */
export function setSettings(
  settings: SettingsView,
  change: Partial<Extract<Intent, { kind: "set_settings" }>>,
): void {
  const { model, model_fixed, mode, send, memory } = settings;
  const kept = { model, model_fixed, mode, send: send.mode, memory };
  dispatch({ kind: "set_settings", ...kept, ...change });
}

/** The chat last asked for, until the core opens it. */
let opening: string | null | undefined;
/**
 * Whether a chat's page has asked for its chat. Before then, the core's open
 * chat, which its first updates give as none, says nothing of where to go.
 */
let routeAsked = false;

/**
 * That an incognito chat was asked for, and the chat open at the time, which
 * it isn't, until it opens.
 */
let starting: { from: string | null } | null = null;

function openChatIntent(chat: string | null): void {
  opening = chat;
  starting = null;
  dispatch({ kind: "open_chat", chat });
}

/** Starts an incognito chat, which shows once it opens, whatever the page. */
export function startIncognito(): void {
  routeAsked = true;
  opening = undefined;
  starting = { from: views.chat?.id ?? null };
  dispatch({ kind: "start_incognito" });
}

function apply(update: Update): void {
  switch (update.kind) {
    case "session":
      forgetAccountGone(update.session);
      views.session = update.session;
      break;
    case "chats":
      forgetDropped(update.chats);
      views.chats = update.chats;
      break;
    case "chat": {
      views.chat = update.chat;
      const chat = update.chat?.id ?? null;
      views.blocks = openChat(views.blocks, chat);
      // An update from before the chat asked for opened says nothing of where
      // to go.
      if (!routeAsked || (opening !== undefined && opening !== chat)) break;
      opening = undefined;
      followOpenChat();
      break;
    }
    case "blocks": {
      const before = views.blocks;
      views.blocks = applyBlocks(before, update);
      announceChanges(before, update);
      break;
    }
    case "homes":
      // A retry can pass through "sharing" while Files is closed.
      for (const id of views.dismissedShares) {
        const last = views.homes.find((h) => h.id === id)?.file_share;
        const next = update.homes.find((h) => h.id === id)?.file_share;
        if (
          last?.kind === "shared" &&
          next?.kind === "shared" &&
          last.id === next.id
        ) {
          continue;
        }
        if (
          last?.kind === "failed" &&
          next?.kind === "failed" &&
          last.path === next.path
        ) {
          continue;
        }
        views.dismissedShares.delete(id);
      }
      views.homes = update.homes;
      if (views.session?.kind === "ready") views.signInSession ??= Symbol();
      followSignIn(update.homes);
      break;
    case "credits":
      views.credits = update.credits;
      break;
    case "credit_history":
      views.creditHistory = update.history;
      break;
    case "models":
      views.models = update.models;
      break;
    case "settings":
      views.settings = update.settings;
      break;
    case "routines":
      views.routines = update.routines;
      break;
    case "bots":
      views.bots = update.bots;
      break;
    case "search":
      views.search = update.search;
      break;
    case "composer":
    case "unsent":
      views.composer = {
        chat: update.chat,
        text: update.text,
        attachments: update.attachments,
        unsent: update.kind === "unsent",
      };
      break;
    case "password_changed":
      views.passwordChanged = { error: update.error };
      break;
    case "error": {
      starting = null;
      // The chat asked for may not exist; stay where the core is.
      if (opening !== undefined) {
        opening = undefined;
        followOpenChat();
      }
      const refused = refusal;
      refusal = null;
      if (refused) refused(update.error);
      else toast({ message: update.error.message, tone: "error" });
      break;
    }
  }
}

/** What forgets what the page keeps of a chat, once it is gone. */
const forgetters = new Set<(chat: string) => void>();

/** What forgets what the page keeps of the account, once it is gone. */
const accountForgetters = new Set<() => void>();

/**
 * The account whose chats the page keeps: the one the last session named,
 * or null once signed out.
 */
let keptFor: string | null = null;

/**
 * Calls `forget` with each chat that goes from the list: one deleted, here
 * or on another device, or asked for and never made. Gives what stops it.
 */
export function onChatGone(forget: (chat: string) => void): () => void {
  forgetters.add(forget);
  return () => forgetters.delete(forget);
}

/**
 * Forgets each chat that `chats` drops from the list, and a message the core
 * gave for its composer. While the account isn't open the core lists no
 * chats, which deletes none but the incognito ones, which end with it.
 */
function forgetDropped(chats: ChatSummary[]): void {
  const ready = views.session?.kind === "ready";
  const listed = new Set(chats.map((chat) => chat.id));
  for (const { id, incognito } of views.chats) {
    if (listed.has(id) || !(ready || incognito)) continue;
    if (incognito) forgetIncognito(id);
    if (views.composer?.chat === id) views.composer = null;
    for (const forget of forgetters) forget(id);
  }
}

/**
 * Calls `forget` each time the account's session on this device ends, as
 * `forgetAccountGone` tells. Gives what stops it.
 */
export function onAccountGone(forget: () => void): () => void {
  accountForgetters.add(forget);
  return () => accountForgetters.delete(forget);
}

/**
 * Forgets what the page keeps of every chat, a new chat's draft too, once
 * the account's session on this device ends, as `session` tells:
 * - at a sign-out, which the account's deletion or reset ends in too;
 * - at a new account's recovery code, as a reset from a mailed link makes
 *   one in place of the open account, under its number or not;
 * - or once the session names another account, as one that another tab
 *   signed in to before this one took it back.
 *
 * A lock keeps it all.
 */
function forgetAccountGone(session: SessionView): void {
  const kept = keptFor;
  switch (session.kind) {
    case "signed_out":
      keptFor = null;
      break;
    case "ready":
      keptFor = session.account.number;
      break;
    case "locked":
    case "recovery_code":
      keptFor = session.account;
      break;
  }
  const gone =
    session.kind === "signed_out" ||
    session.kind === "recovery_code" ||
    (kept !== null && keptFor !== kept);
  if (gone || session.kind !== "ready") {
    views.signInSession = null;
    forgetSignIns();
  }
  if (!gone) return;
  views.dismissedShares.clear();
  if (demoBuild) views.demoReplyPath = null;
  views.composer = null;
  for (const forget of accountForgetters) forget();
}

/**
 * Puts the open chat in the address bar, while a chat's page shows, or on any
 * page an incognito chat just started: in place of a new chat's page or of a
 * chat that went, else as a new entry.
 */
function followOpenChat(): void {
  const route = shownRoute();
  const chat = views.chat?.id ?? null;
  const incognito = views.chat?.incognito ? chat : null;
  const started = !!starting && !!incognito && incognito !== starting.from;
  if (started) starting = null;

  const onChat = route.page === "chat";
  if (!(onChat || started) || (onChat && route.chat === chat)) return;
  const replace = onChat && (route.chat === null || chat === null);
  const path = incognito ? "/" : chatPath(chat);
  navigate(path, { replace, incognito });
}

/**
 * Opens the chat a chat's page names, unless the core has it open or is
 * opening it: after a link, or a move through history.
 */
export function openRoutedChat(chat: string | null): void {
  routeAsked = true;
  const target = opening !== undefined ? opening : (views.chat?.id ?? null);
  if (chat === target) return;
  if (chat !== null && awaitsSync(chat)) return;
  openChatIntent(chat);
}

/**
 * Whether a chat's page waits for the sync before it asks for `chat`. One
 * that this device hasn't read yet, as on a new device, may come as the log
 * catches up, so it is asked for once it shows or the sync is done. A first
 * sync lists only the chats made here, so it is done only once it has read
 * the whole log, offline or refused meanwhile.
 */
export function awaitsSync(chat: string): boolean {
  const sync =
    views.session?.kind === "ready" ? views.session.account.sync : null;
  const reading = sync?.state.kind === "connecting" || sync?.first_sync;
  return !!reading && !views.chats.some((summary) => summary.id === chat);
}

/** Null until the log has been read. An empty list then means no live links. */
export function sharedLinks() {
  const session = views.session;
  if (session?.kind !== "ready" || session.account.sync.first_sync) return null;
  return session.account.shares ?? [];
}

/**
 * Whether lexe.bot erases what is deleted, as a chat, as the log last said:
 * not until the account is open and its log read.
 */
export function erasesDeleted(): boolean {
  const session = views.session;
  return session?.kind === "ready" && session.account.erases;
}

/**
 * Whether lexe.bot also erases the notes of a memory that is cleared, as the
 * log last said: not until the account is open and its log read.
 */
export function erasesEntries(): boolean {
  const session = views.session;
  return session?.kind === "ready" && session.account.erases_entries;
}
