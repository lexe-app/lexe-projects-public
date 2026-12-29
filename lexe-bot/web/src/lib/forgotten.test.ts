// @vitest-environment happy-dom
// What the page forgets. A chat deleted, here or on another device, takes
// its draft, the draft's files and its notification. The account's session
// gone from this device takes every chat's, and a new chat's draft too. A
// lock takes none of them.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  AttachmentView,
  ChatSummary,
  Client,
  ErrorView,
  RunView,
  SessionView,
  Update,
} from "../../wasm/lexe_bot_wasm.js";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("./client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));
const confirmDialog = vi.hoisted(() => vi.fn(async () => true));
vi.mock("../ui/confirm", () => ({ confirmDialog }));

/** The system's notifications, as the page made them. */
class FakeNotification {
  static permission: NotificationPermission = "granted";
  static made: FakeNotification[] = [];
  onclick: (() => void) | null = null;
  closed = false;

  constructor(
    readonly title: string,
    readonly options: NotificationOptions,
  ) {
    FakeNotification.made.push(this);
  }

  close() {
    this.closed = true;
  }
}

let unmountApp = () => {};
beforeEach(() => {
  vi.stubGlobal("Notification", FakeNotification);
  FakeNotification.made = [];
  // The page unseen, so that a turn's end is told.
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  Object.defineProperty(document, "visibilityState", {
    configurable: true,
    value: "hidden",
  });
});
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  Reflect.deleteProperty(document, "visibilityState");
  localStorage.clear();
});

const HOME = "cd".repeat(16);
const A = "ab".repeat(16);
const B = "ef".repeat(16);

const chat = (id: string, run: RunView = "idle"): ChatSummary => ({
  id,
  home: HOME,
  title: `Chat ${id.slice(0, 2)}`,
  updated_at: 0,
  run,
  pending: false,
  held: true,
  unread: false,
  bot: null,
  level: null,
});

/** The core's update of the open account, its log live. */
const READY: Update = {
  kind: "session",
  session: {
    kind: "ready",
    account: {
      number: "1234 567 894",
      email: null,
      email_refused: false,
      changing_password: false,
      deletion: null,
      sync: { state: { kind: "live" }, first_sync: false },
      file_cache: "mb100",
      model_consent: true,
      erases: true,
      erases_entries: true,
    } as AccountView,
  },
};
const LOCKED: Update = {
  kind: "session",
  session: {
    kind: "locked",
    account: "1234 567 894",
    error: null,
    keep_unlocked: null,
  },
};
const chats = (...chats: ChatSummary[]): Update => ({ kind: "chats", chats });
const session = (session: SessionView): Update => ({
  kind: "session",
  session,
});
/** Signed out, as after a sign-out, or with `error` as the account went. */
const signedOut = (error: ErrorView | null = null) =>
  session({
    kind: "signed_out",
    error,
    sign_up_unfinished: false,
    keep_unlocked: null,
  });

/** What a send carries of `name`, uploaded. */
const attached = (name: string): AttachmentView => ({
  hash: `hash-of-${name}`,
  name,
  media_type: "text/plain",
  size: 5,
});

/**
 * The app on a client whose updates the test gives, the account open with
 * chats A and B, and the drafts and the delete the app uses.
 */
async function start() {
  vi.resetModules();
  history.replaceState(null, "", "/");
  // The app's modules afresh, Svelte with them.
  const { flushSync, mount, unmount } = await import("svelte");
  const app = await import("./views.svelte");
  const { device } = await import("./device.svelte");
  device.setNotify(true);
  const sent: { kind: string; chat?: string | null }[] = [];
  let apply = (_: Update) => {};
  app.connect({
    subscribe: (to: (update: Update) => void) => {
      apply = to;
    },
    dispatch: (intent: { kind: string }) => sent.push(intent),
  } as unknown as Client);
  const update = (...updates: Update[]) => {
    for (const each of updates) apply(each);
    flushSync();
  };
  update({ kind: "chat", chat: null }, READY, chats(chat(A), chat(B)));

  const App = (await import("../App.svelte")).default;
  const target = document.body.appendChild(document.createElement("div"));
  const mounted = mount(App, { target });
  unmountApp = () => unmount(mounted);
  flushSync();
  const { draftOf } = await import("../chat/drafts.svelte");
  const { deleteChat } = await import("./actions");
  return { update, sent, draftOf, deleteChat };
}

describe("a deleted chat", () => {
  it("takes its draft and files, deleted here or elsewhere, and only its", async () => {
    const { update, sent, draftOf, deleteChat } = await start();
    for (const [id, text] of [
      [A, "Half a thought"],
      [B, "Pack light"],
      [null, "A new idea"],
    ] as const) {
      draftOf(id).fill(text, [attached(`${text}.txt`)]);
    }
    const a = draftOf(A);

    // The core lists no chats while the account is locked, which deletes
    // none.
    update(LOCKED, chats());
    update(READY, chats(chat(A), chat(B)));
    expect(draftOf(A)).toBe(a);
    expect(a.text).toBe("Half a thought");
    expect(a.files).toHaveLength(1);

    // Deleted here: the core drops it from the list, and closes it.
    await deleteChat({ id: A, title: "Chat ab" });
    expect(sent).toContainEqual({ kind: "delete", chat: A });
    update(chats(chat(B)), { kind: "chat", chat: null });
    expect(a.empty).toBe(true);
    expect(draftOf(A)).not.toBe(a);
    expect(draftOf(A).empty).toBe(true);
    expect(draftOf(B).text).toBe("Pack light");

    // Deleted on another device: the list drops it.
    const b = draftOf(B);
    update(chats());
    expect(b.empty).toBe(true);
    expect(draftOf(null).text).toBe("A new idea");
    expect(draftOf(null).files).toHaveLength(1);
  });

  it("closes its notification, and counts it no more", async () => {
    const { update } = await start();
    update(chats(chat(A, "thinking"), chat(B, "thinking")));
    update(chats(chat(A), chat(B)));
    const told = () => FakeNotification.made.map((made) => made.options.tag);
    expect(told()).toEqual([A, B]);
    expect(document.title).toMatch(/^\(2\) /);

    update(LOCKED, chats());
    update(READY, chats(chat(A), chat(B)));
    expect(FakeNotification.made.some((made) => made.closed)).toBe(false);

    update(chats(chat(B)));
    const [toldA, toldB] = FakeNotification.made;
    expect(toldA.closed).toBe(true);
    expect(toldB.closed).toBe(false);
    expect(document.title).toMatch(/^\(1\) /);
  });
});

describe("the account's session gone from this device", () => {
  /**
   * The app with a draft and a file in chat A's composer and a new chat's,
   * and A's turn told in a notification.
   */
  async function withDrafts() {
    const app = await start();
    app.update(chats(chat(A, "thinking"), chat(B)));
    app.update(chats(chat(A), chat(B)));
    const a = app.draftOf(A);
    a.fill("Half a thought", [attached("notes.txt")]);
    const fresh = app.draftOf(null);
    fresh.fill("A new idea", [attached("idea.txt")]);
    const [told] = FakeNotification.made;
    return { ...app, a, fresh, told };
  }

  it("takes every draft and notification at a sign-out, and none at a lock", async () => {
    const { update, draftOf, a, fresh, told } = await withDrafts();
    expect(document.title).toMatch(/^\(1\) /);

    update(LOCKED, chats());
    update(READY, chats(chat(A), chat(B)));
    expect(draftOf(A)).toBe(a);
    expect(draftOf(null)).toBe(fresh);
    expect(fresh.text).toBe("A new idea");
    expect(fresh.files).toHaveLength(1);
    expect(told.closed).toBe(false);

    update(signedOut(), chats());
    for (const draft of [a, fresh]) expect(draft.empty).toBe(true);
    expect(draftOf(null)).not.toBe(fresh);
    expect(draftOf(A).empty).toBe(true);
    expect(told.closed).toBe(true);
    expect(document.title).toBe("lexe.bot");
  });

  it("takes them as the account goes, a new account comes or another opens", async () => {
    const elsewhere = session({ kind: "open_elsewhere", error: null });
    const other = session({
      kind: "locked",
      account: "9876 543 210",
      error: null,
      keep_unlocked: null,
    });
    // As a reset from a mailed link makes, in place of the open account.
    const recovery = session({
      kind: "recovery_code",
      account: "1234 567 894",
      code: "ABCD EFGH IJKL MNOP QRST UVWX YZ23 4567",
      email: null,
    });
    const gone = [
      [signedOut({ kind: "account_deleted", message: "It was deleted." })],
      [signedOut({ kind: "account_reset", message: "It was reset." })],
      [recovery],
      // Another tab held the account meanwhile, and signed in to another.
      [elsewhere, other],
    ];
    for (const updates of gone) {
      const { update, a, fresh, told } = await withDrafts();
      update(...updates);
      for (const draft of [a, fresh]) expect(draft.empty).toBe(true);
      expect(told.closed).toBe(true);
      unmountApp();
      FakeNotification.made = [];
    }

    // The account held elsewhere a while is the same account.
    const { update, a, told } = await withDrafts();
    update(elsewhere, READY);
    expect(a.text).toBe("Half a thought");
    expect(told.closed).toBe(false);
  });
});
