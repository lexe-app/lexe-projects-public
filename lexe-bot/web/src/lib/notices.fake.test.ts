// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("./client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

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

/** Each notification's title and body. */
const said = () =>
  FakeNotification.made.map(({ title, options }) => [title, options.body]);

let focused = true;
function setSeen(seen: boolean) {
  focused = seen;
  Object.defineProperty(document, "visibilityState", {
    configurable: true,
    value: seen ? "visible" : "hidden",
  });
  document.dispatchEvent(new Event("visibilitychange"));
}

beforeEach(() => {
  vi.resetModules();
  localStorage.setItem("lexe-bot:notify", "on");
  vi.stubGlobal("Notification", FakeNotification);
  vi.spyOn(document, "hasFocus").mockImplementation(() => focused);
  FakeNotification.made = [];
  setSeen(true);
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  Reflect.deleteProperty(document, "visibilityState");
  localStorage.clear();
});

describe("a turn's end while the tab is away, on the fake", () => {
  it("counts in the title and notifies, until the tab is seen", {
    timeout: 60_000,
  }, async () => {
    const { views, dispatch, flushSync } = await startApp("signed_in");
    const live = () =>
      views.session?.kind === "ready" &&
      views.session.account.sync.state.kind === "live";
    await until(() => expect(live()).toBe(true));
    const run = () => views.chat?.run;

    setSeen(false);
    const text = "Give me a quick fact";
    dispatch({ kind: "send", chat: null, text, model: null });
    await until(() => {
      flushSync();
      expect(document.title).toMatch(/^\(1\) .+ · lexe\.bot$/);
    });
    const chat = views.chat!;
    expect(said()).toEqual([[chat.title, "Finished"]]);
    expect(FakeNotification.made[0].options.tag).toBe(chat.id);

    // A failed turn in the same chat counts once, in the chat's words.
    dispatch({ kind: "send", chat: chat.id, text: "Please fail", model: null });
    await until(() => expect(said()).toHaveLength(2));
    const end = views.blocks.items.at(-1)?.content;
    if (end?.kind !== "turn_end" || end.outcome.kind !== "failed") {
      throw new Error("The turn didn't fail");
    }
    expect(said()[1]).toEqual([chat.title, end.outcome.message]);
    expect(document.title).toBe(`(1) ${chat.title} · lexe.bot`);

    // Seen again, the count goes.
    setSeen(true);
    flushSync();
    expect(document.title).toBe(`${chat.title} · lexe.bot`);

    // A turn the user stopped says nothing.
    setSeen(false);
    const long = "Write a long plan for a trip to Lisbon";
    dispatch({ kind: "send", chat: chat.id, text: long, model: null });
    await until(() => {
      const last = views.blocks.items.at(-1)?.content;
      expect(last?.kind === "assistant" && last.streaming).toBe(true);
    });
    dispatch({ kind: "stop", chat: chat.id });
    const stopped = () => {
      const last = views.blocks.items.at(-1)?.content;
      return last?.kind === "turn_end" && last.outcome.kind === "stopped";
    };
    await until(() => expect(run() === "idle" && stopped()).toBe(true));
    flushSync();
    // Told "Finished" where the stop shows after the run, then taken back.
    expect(FakeNotification.made.slice(2).every((n) => n.closed)).toBe(true);
    expect(document.title).toBe(`${chat.title} · lexe.bot`);
  });
});
