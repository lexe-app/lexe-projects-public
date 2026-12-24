// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Block,
  ChatSummary,
  RunView,
  TurnOutcome,
} from "../../wasm/lexe_bot_wasm.js";
import type { BlockList } from "./blocks";
import { device } from "./device.svelte";
import { TurnNotices } from "./notices.svelte";
import { router } from "./router.svelte";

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

/** What each notification said: its title, body and tag. */
const said = () =>
  FakeNotification.made.map(({ title, options }) => [
    title,
    options.body,
    options.tag,
  ]);

const chat = (id: string, run: RunView): ChatSummary => ({
  id,
  home: "cloud",
  title: `Chat ${id}`,
  updated_at: 0,
  run,
  pending: false,
  held: true,
  unread: false,
  bot: null,
  level: null,
});
const user = (key: string) =>
  ({ key, at: 1, content: { kind: "user", text: "Hi" } }) as Block;
const reply = (key: string): Block => ({
  key,
  at: 1,
  content: {
    kind: "assistant",
    node: key,
    markdown: [],
    streaming: false,
    model: "",
    branches: null,
  },
});
const ended = (key: string, outcome: TurnOutcome) =>
  ({ key, at: null, content: { kind: "turn_end", outcome } }) as Block;
const open = (chat: string | null, ...items: Block[]): BlockList => ({
  chat,
  items,
});
const NONE = open(null);

/** Whether the page shows and its window has focus. */
let focused = false;
function setSeen(seen: boolean) {
  focused = seen;
  Object.defineProperty(document, "visibilityState", {
    configurable: true,
    value: seen ? "visible" : "hidden",
  });
  document.dispatchEvent(new Event("visibilitychange"));
}

let notices: TurnNotices;
beforeEach(() => {
  vi.stubGlobal("Notification", FakeNotification);
  vi.spyOn(document, "hasFocus").mockImplementation(() => focused);
  FakeNotification.permission = "granted";
  FakeNotification.made = [];
  device.setNotify(true);
  notices = new TurnNotices();
  setSeen(false);
});
afterEach(() => {
  notices.close();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  Reflect.deleteProperty(document, "visibilityState");
  localStorage.clear();
});

describe("the notices of a turn's end", () => {
  it("count the chats that ended or asked while unseen, until seen", () => {
    notices.follow([chat("a", "thinking"), chat("b", "tool")], NONE, true);
    expect(notices.unseen.size).toBe(0);

    const later = [chat("a", "idle"), chat("b", "waiting_approval")];
    notices.follow(later, NONE, true);
    expect(notices.unseen.size).toBe(2);
    // The same views again are no news.
    notices.follow(later, NONE, true);
    expect(notices.unseen.size).toBe(2);

    // Shown but not focused, it isn't seen yet.
    focused = false;
    Object.defineProperty(document, "visibilityState", { value: "visible" });
    document.dispatchEvent(new Event("visibilitychange"));
    expect(notices.unseen.size).toBe(2);
    focused = true;
    window.dispatchEvent(new Event("focus"));
    expect(notices.unseen.size).toBe(0);
  });

  it("say nothing of a turn watched, a log catching up or a new chat", () => {
    notices.follow([chat("a", "thinking")], NONE, true);
    setSeen(true);
    notices.follow([chat("a", "idle")], NONE, true);
    setSeen(false);
    notices.follow([chat("a", "thinking")], NONE, false);
    notices.follow([chat("a", "idle")], NONE, false);
    notices.follow(
      [chat("a", "idle"), chat("b", "waiting_approval")],
      NONE,
      true,
    );
    expect(notices.unseen.size).toBe(0);
    expect(said()).toEqual([]);
  });

  it("say how each turn ended, as its chat shows it", () => {
    const outcomes: [TurnOutcome | null, string][] = [
      [null, "Finished"],
      [
        { kind: "failed", message: "The model didn't answer." },
        "The model didn't answer.",
      ],
      [
        { kind: "no_credit", message: "You're out of credit." },
        "You're out of credit.",
      ],
      [{ kind: "steps", steps: 200 }, "Stopped after 200 steps."],
      [{ kind: "no_answer" }, "No answer came back."],
      [
        { kind: "cut" },
        "The model reached its reply limit before it finished.",
      ],
    ];
    for (const [outcome, body] of outcomes) {
      FakeNotification.made = [];
      notices.follow([chat("a", "idle")], open("a", user("u1")), true);
      notices.follow([chat("a", "thinking")], open("a", user("u1")), true);
      const last = outcome ? ended("e1", outcome) : reply("r1");
      notices.follow([chat("a", "idle")], open("a", user("u1"), last), true);
      expect(said()).toEqual([["Chat a", body, "a"]]);
    }

    // Asking, and an end in a chat that isn't open, whose words this device
    // can't read.
    FakeNotification.made = [];
    notices.follow([chat("a", "tool"), chat("b", "thinking")], NONE, true);
    notices.follow(
      [chat("a", "waiting_approval"), chat("b", "idle")],
      NONE,
      true,
    );
    expect(said()).toEqual([
      ["Chat a", "Needs your OK", "a"],
      ["Chat b", "Ended", "b"],
    ]);
  });

  it("take the words of an early end that comes after the run", () => {
    const start = open("a", user("u1"));
    notices.follow([chat("a", "idle")], start, true);
    notices.follow([chat("a", "thinking")], start, true);
    const idle = [chat("a", "idle")];
    notices.follow(idle, start, true);
    expect(said()).toEqual([["Chat a", "Finished", "a"]]);

    const failed = { kind: "failed", message: "The home stopped." } as const;
    notices.follow(idle, open("a", user("u1"), ended("e1", failed)), true);
    expect(said()).toEqual([
      ["Chat a", "Finished", "a"],
      ["Chat a", "The home stopped.", "a"],
    ]);
    expect(notices.unseen.size).toBe(1);
  });

  it("say nothing of a turn the user stopped, even once it shows late", () => {
    const start = open("a", user("u1"));
    const stopped = ended("e1", { kind: "stopped" });
    notices.follow([chat("a", "idle")], start, true);
    notices.follow([chat("a", "thinking")], start, true);
    notices.follow([chat("a", "idle")], open("a", user("u1"), stopped), true);
    expect(said()).toEqual([]);
    expect(notices.unseen.size).toBe(0);

    // Stopped where the log tells it after the run went idle.
    notices.follow([chat("a", "thinking")], start, true);
    const idle = [chat("a", "idle")];
    notices.follow(idle, start, true);
    const [finished] = FakeNotification.made;
    expect(finished.options.body).toBe("Finished");
    notices.follow(
      idle,
      open("a", user("u1"), ended("e2", { kind: "stopped" })),
      true,
    );
    expect(finished.closed).toBe(true);
    expect(notices.unseen.size).toBe(0);
  });

  it("close their notifications once the page is seen", () => {
    const start = open("a", user("u1"));
    notices.follow([chat("a", "thinking"), chat("b", "tool")], start, true);
    const idle = [chat("a", "idle"), chat("b", "idle")];
    notices.follow(idle, start, true);
    expect(said()).toEqual([
      ["Chat a", "Finished", "a"],
      ["Chat b", "Ended", "b"],
    ]);

    setSeen(true);
    expect(FakeNotification.made.map((n) => n.closed)).toEqual([true, true]);
    // A stop the log tells late, once seen, tells nothing more.
    const stopped = ended("e1", { kind: "stopped" });
    notices.follow(idle, open("a", user("u1"), stopped), true);
    expect(FakeNotification.made).toHaveLength(2);
    expect(notices.unseen.size).toBe(0);
  });

  it("don't take an earlier turn's end for this one's", () => {
    const failed = ended("e1", { kind: "failed", message: "It failed." });
    const before = open("a", user("u1"), failed);
    notices.follow([chat("a", "idle")], before, true);
    // Try again: the same message, its earlier end still under it.
    notices.follow([chat("a", "thinking")], before, true);
    notices.follow([chat("a", "idle")], before, true);
    expect(said()).toEqual([["Chat a", "Finished", "a"]]);
  });

  it("notify only once turned on, and the browser allows it", () => {
    device.setNotify(false);
    notices.follow([chat("a", "thinking")], NONE, true);
    notices.follow([chat("a", "idle")], NONE, true);
    device.setNotify(true);
    FakeNotification.permission = "denied";
    notices.follow([chat("a", "thinking")], NONE, true);
    notices.follow([chat("a", "idle")], NONE, true);
    expect(said()).toEqual([]);
    // The title counts it all the same.
    expect(notices.unseen.size).toBe(1);
  });

  it("open the chat a notification names, once clicked", () => {
    const focus = vi.spyOn(window, "focus").mockImplementation(() => {});
    notices.follow([chat("a", "thinking")], NONE, true);
    notices.follow([chat("a", "idle")], NONE, true);
    const [notification] = FakeNotification.made;
    notification.onclick?.();
    expect(focus).toHaveBeenCalled();
    expect(router.path).toBe("/chat/a");
    expect(notification.closed).toBe(true);
  });
});
