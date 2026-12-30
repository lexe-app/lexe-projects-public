// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  ChatSummary,
  ChatView,
  Client,
  Intent,
  Update,
} from "../../wasm/lexe_bot_wasm.js";
import type { DemoAction, DemoPlayback } from "../lib/demo";
import { creditsView } from "../test/credits";

const makeClient = vi.hoisted(() => vi.fn<() => Promise<Client>>());
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

let unmountApp = () => {};
afterEach(async () => {
  await unmountApp();
  document.body.replaceChildren();
  vi.unstubAllEnvs();
  vi.resetAllMocks();
});

const STORIES = ["ab".repeat(16), "cd".repeat(16)];
const HOME = "ef".repeat(16);
const SIGN_UP = "https://lexe.bot/individuals/?utm_source=demo#waitlist";
const REPLY = "This is a demo. Sign up to ask your own.";
const ACCOUNT = {
  number: "1234 567 894",
  email: null,
  email_refused: false,
  changing_password: false,
  deletion: null,
  sync: { state: { kind: "live" }, first_sync: false },
  file_cache: "mb100",
  model_consent: true,
} as AccountView;

function story(id: string, index: number): ChatSummary {
  return {
    id,
    home: HOME,
    title: `Story ${index + 1}`,
    updated_at: index,
    run: "idle",
    pending: false,
    held: true,
    unread: false,
    bot: null,
    level: null,
  };
}

function opened(index: number): ChatView {
  const { id, home, title, run, pending, held, bot, level } = story(
    STORIES[index],
    index,
  );
  return {
    id,
    home,
    title,
    model: null,
    run,
    model_quiet: false,
    cost: null,
    waiting_since: null,
    pending,
    held,
    browser: false,
    bot,
    level,
  };
}

async function start(clientKind: string, initial: DemoPlayback, path = "/") {
  vi.resetModules();
  vi.stubEnv("VITE_LEXE_BOT_CLIENT", clientKind);
  history.replaceState(null, "", path);

  const { flushSync, mount, unmount } = await import("svelte");
  const { navigate } = await import("../lib/router.svelte");
  const App = (await import("../App.svelte")).default;

  let apply = (_update: Update) => {};
  let play = (_playback: DemoPlayback) => {};
  const sub = { close: vi.fn(), free: vi.fn() };
  const subscribeDemo = vi.fn((callback: (playback: DemoPlayback) => void) => {
    play = callback;
    play(initial);
    return sub;
  });
  const demoControl = vi.fn<(chat: string, action: DemoAction) => void>();
  const dispatch = vi.fn<(intent: Intent) => void>();
  makeClient.mockResolvedValue({
    subscribe(callback: (update: Update) => void) {
      apply = callback;
      apply({ kind: "chat", chat: null });
      apply({ kind: "session", session: { kind: "ready", account: ACCOUNT } });
      apply({ kind: "credits", credits: creditsView(null) });
      apply({ kind: "chats", chats: STORIES.map(story).reverse() });
    },
    subscribeDemo,
    demoControl,
    dispatch,
  } as unknown as Client);

  const target = document.body.appendChild(document.createElement("div"));
  const mounted = mount(App, { target });
  const remove = async () => {
    unmountApp = () => {};
    await unmount(mounted);
  };
  unmountApp = remove;
  await vi.waitFor(() =>
    expect(target.querySelector("main#main h1")).not.toBeNull(),
  );

  return {
    target,
    sub,
    subscribeDemo,
    demoControl,
    dispatch,
    remove,
    update(update: Update) {
      flushSync(() => apply(update));
    },
    playback(playback: DemoPlayback) {
      flushSync(() => play(playback));
    },
    go(path: string) {
      flushSync(() => navigate(path));
    },
    type(text: string) {
      const box = target.querySelector(
        "textarea#composer-text",
      ) as HTMLTextAreaElement;
      box.value = text;
      flushSync(() => box.dispatchEvent(new Event("input", { bubbles: true })));
      return box;
    },
  };
}

const demoBar = (target: Element) =>
  target.querySelector('section[aria-label="Demo playback"]');
const controls = (target: Element) =>
  [...(demoBar(target)?.querySelectorAll("button, a") ?? [])].map((control) =>
    control.textContent?.trim(),
  );

describe("recorded demo", () => {
  it("uses the player phase and story even on a page without a chat", async () => {
    const app = await start(
      "demo",
      {
        chats: STORIES,
        index: 0,
        phase: "playing",
      },
      "/files",
    );
    const bar = demoBar(app.target)!;
    const toggle = bar.querySelector("button")!;
    const next = bar.querySelector<HTMLButtonElement>(
      `button[value="${STORIES[0]}"]`,
    )!;
    expect(controls(app.target)).toEqual(["Pause", "Next", "Sign up"]);
    expect(bar.querySelector("a")?.getAttribute("href")).toBe(SIGN_UP);

    toggle.click();
    expect(app.demoControl).toHaveBeenLastCalledWith(STORIES[0], "pause");
    expect(controls(app.target)).toEqual(["Pause", "Next", "Sign up"]);

    app.playback({ chats: STORIES, index: 0, phase: "paused" });
    expect(bar.querySelector("button")).toBe(toggle);
    expect(controls(app.target)).toEqual(["Resume", "Next", "Sign up"]);
    toggle.click();
    expect(app.demoControl).toHaveBeenLastCalledWith(STORIES[0], "resume");

    app.go("/settings/account");
    expect(demoBar(app.target)).toBe(bar);
    next.click();
    expect(app.demoControl).toHaveBeenLastCalledWith(STORIES[0], "next");
    app.playback({ chats: STORIES, index: 1, phase: "loading" });
    expect(controls(app.target)).toEqual(["Sign up"]);
    app.playback({ chats: STORIES, index: 1, phase: "ended" });
    expect(controls(app.target)).toEqual(["Replay", "Sign up"]);
    expect(bar.querySelector("a")?.getAttribute("href")).toBe("/?story=1");
    expect(location.pathname).toBe("/settings/account");

    await app.remove();
    expect(app.sub.close).toHaveBeenCalledOnce();
    expect(app.sub.free).toHaveBeenCalledOnce();
  });

  it("opens the selected story on entry and uses manifest order for sidebar restart", async () => {
    const { target, update, playback, dispatch } = await start(
      "demo",
      { chats: STORIES, index: 1, phase: "loading" },
      "/?story=1",
    );
    update({ kind: "chat", chat: opened(1) });
    expect(location.search).toBe("?story=1");
    playback({ chats: STORIES, index: 1, phase: "playing" });
    expect(location.pathname).toBe(`/chat/${STORIES[1]}`);
    expect(dispatch).not.toHaveBeenCalledWith({
      kind: "open_chat",
      chat: null,
    });
    expect(controls(target)).toEqual(["Pause", "Sign up"]);

    for (const [index, id] of STORIES.entries()) {
      const link = target.querySelector(`a[data-chat="${id}"]`);
      expect(link?.getAttribute("href")).toBe(`/?story=${index}`);
      expect(link?.textContent).toContain("Play from the start");
    }
  });

  it("offers Next after an earlier story ends and Replay after a single story ends", async () => {
    const { target, playback } = await start("demo", {
      chats: [],
      index: 0,
      phase: "empty",
    });
    expect(controls(target)).toEqual(["Sign up"]);
    playback({ chats: STORIES, index: 0, phase: "failed" });
    expect(controls(target)).toEqual(["Sign up"]);
    playback({ chats: STORIES, index: 0, phase: "ended" });
    expect(controls(target)).toEqual(["Next", "Sign up"]);

    const chats = [STORIES[0]];
    playback({ chats, index: 0, phase: "playing" });
    expect(controls(target)).toEqual(["Pause", "Sign up"]);
    playback({ chats, index: 0, phase: "ended" });
    expect(controls(target)).toEqual(["Replay", "Sign up"]);
    expect(demoBar(target)?.querySelector("a")?.getAttribute("href")).toBe(
      "/?story=0",
    );
  });

  it("keeps a draft through ordinary navigation and intercepts sends and files", async () => {
    const { target, type, go, dispatch } = await start("demo", {
      chats: [],
      index: 0,
      phase: "empty",
    });
    const { tick } = await import("svelte");
    type("Carry this draft");
    await tick();
    go("/settings");
    expect(target.querySelector("textarea#composer-text")).toBeNull();
    go("/");
    const box = target.querySelector<HTMLTextAreaElement>("#composer-text")!;
    expect(box.value).toBe("Carry this draft");
    expect(
      target.querySelector('button[aria-label="Attach files"]'),
    ).toBeNull();
    dispatch.mockClear();

    box.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "Enter",
        bubbles: true,
        cancelable: true,
      }),
    );
    await vi.waitFor(() => expect(box.value).toBe(""));
    const reply = target.querySelector(".demo-reply");
    expect(reply?.textContent).toContain(REPLY);
    expect(reply?.querySelector("a")?.getAttribute("href")).toBe(SIGN_UP);
    type("Never submit this either");
    target
      .querySelector<HTMLButtonElement>('button[aria-label="Send"]')!
      .click();

    const { Draft } = await import("../chat/drafts.svelte");
    const attach = vi.spyOn(Draft.prototype, "attach");
    const file = new File(["synthetic"], "sample.txt");
    for (const [kind, property, at] of [
      ["paste", "clipboardData", box],
      ["drop", "dataTransfer", target.querySelector(".chat-page")!],
    ] as const) {
      const event = new Event(kind, { bubbles: true, cancelable: true });
      Object.defineProperty(event, property, {
        value: { types: ["Files"], files: [file] },
      });
      expect(at.dispatchEvent(event)).toBe(false);
    }
    expect(attach).not.toHaveBeenCalled();
    expect(dispatch).not.toHaveBeenCalled();
    attach.mockRestore();
  });
});

it.each(["fake", "dev", "staging", "prod"])(
  "keeps the ordinary %s composer and chat links",
  async (client) => {
    const { target, subscribeDemo, dispatch, type } = await start(client, {
      chats: STORIES,
      index: 0,
      phase: "playing",
    });
    expect(demoBar(target)).toBeNull();
    expect(subscribeDemo).not.toHaveBeenCalled();
    expect(
      target.querySelector('button[aria-label="Attach files"]'),
    ).not.toBeNull();
    expect(
      target
        .querySelector(`a[data-chat="${STORIES[0]}"]`)
        ?.getAttribute("href"),
    ).toBe(`/chat/${STORIES[0]}`);
    type("A normal message");
    target
      .querySelector<HTMLButtonElement>('button[aria-label="Send"]')!
      .click();
    expect(dispatch).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "send", text: "A normal message" }),
    );
    expect(target.querySelector(".demo-reply")).toBeNull();
  },
);
