// @vitest-environment happy-dom
import { flushSync, mount, unmount } from "svelte";
import {
  afterAll,
  afterEach,
  beforeAll,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import type {
  Block,
  Branches,
  ChatView,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { NO_BLOCKS } from "../lib/blocks";
import { chatPath, navigate } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { BOX } from "../test/box";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import ChatPage from "./ChatPage.svelte";
import List from "./follow.test.svelte";

/** A row, and the height it lays out at. */
interface Row {
  key: string;
  height: number;
}

/** The list's viewport, in px. */
const VIEWPORT = 300;
/**
 * The height of a chat's block, which has no `data-height`: the list's
 * estimate, so that measuring one moves nothing.
 */
const BLOCK = 160;

/**
 * Lays the list out as far as the virtualizer reads it, which happy-dom
 * doesn't: a row is as tall as its `data-height`, or `BLOCK`, the scroller
 * shows `VIEWPORT` px of its sizer, and a scroll is clamped to its range and
 * reported by a `scroll` event a task later, as Chrome reports it even to an
 * element that has left the page by then. Returns the page's controls.
 */
function layOutList() {
  const tops = new WeakMap<Element, number>();
  const isRow = (e: Element) => !!e.parentElement?.classList.contains("window");
  const isScroller = (e: Element) => e.classList.contains("scroller");
  const sizerHeight = (e: Element) =>
    Number.parseFloat((e.firstElementChild as HTMLElement).style.height) || 0;
  const maxTop = (e: Element) => Math.max(sizerHeight(e) - VIEWPORT, 0);

  /** While the page is hidden: what it holds until it shows again. */
  let held: (() => void)[] | null = null;
  /** How far the page's clock is ahead of the real one, in ms. */
  let ahead = 0;
  const setVisibility = (state: DocumentVisibilityState) => {
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      value: state,
    });
    document.dispatchEvent(new Event("visibilitychange"));
  };

  const layout: Record<string, PropertyDescriptor> = {
    offsetHeight: {
      get(this: HTMLElement) {
        if (!isRow(this)) return 0;
        const height = this.firstElementChild?.getAttribute("data-height");
        return height ? Number(height) : BLOCK;
      },
    },
    clientHeight: {
      get(this: HTMLElement) {
        return isScroller(this) ? VIEWPORT : 0;
      },
    },
    scrollHeight: {
      get(this: HTMLElement) {
        return isScroller(this) ? sizerHeight(this) : 0;
      },
    },
    scrollTop: {
      get(this: HTMLElement) {
        const top = tops.get(this) ?? 0;
        return isScroller(this) ? Math.min(top, maxTop(this)) : top;
      },
      set(this: HTMLElement, value: number) {
        const top = isScroller(this) ? Math.min(value, maxTop(this)) : value;
        tops.set(this, Math.max(top, 0));
        const report = () => this.dispatchEvent(new Event("scroll"));
        if (held) held.push(report);
        else setTimeout(report);
      },
    },
  };
  beforeAll(() => {
    for (const [name, property] of Object.entries(layout)) {
      Object.defineProperty(HTMLElement.prototype, name, {
        configurable: true,
        ...property,
      });
    }
    const frame = window.requestAnimationFrame.bind(window);
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((run) => {
      if (!held) return frame(run);
      held.push(() => run(window.performance.now()));
      return 0;
    });
    const now = window.performance.now.bind(window.performance);
    vi.spyOn(window.performance, "now").mockImplementation(() => now() + ahead);
  });
  afterAll(() => {
    for (const name of Object.keys(layout)) {
      Reflect.deleteProperty(HTMLElement.prototype, name);
    }
    Reflect.deleteProperty(document, "visibilityState");
    vi.restoreAllMocks();
  });

  return {
    /** Hides the page: as in a browser, it reports no scroll, runs no frame. */
    hide() {
      held = [];
      setVisibility("hidden");
    },
    /**
     * Shows the page a minute later: it says so, then reports the scrolls
     * and runs the frames it held.
     */
    show() {
      const ran = held ?? [];
      held = null;
      ahead += 60_000;
      setVisibility("visible");
      for (const run of ran) setTimeout(run);
    },
  };
}

const page = layOutList();

/** Past the virtualizer's 150 ms scroll, and the scrolls it starts. */
const settle = () => new Promise((done) => setTimeout(done, 200));

/** How far `scroller` is from its end. */
const fromEnd = (scroller: HTMLElement) =>
  scroller.scrollHeight - scroller.scrollTop - VIEWPORT;

describe("the chat's list", () => {
  const blocks = Array.from({ length: 10 }, (_, i) => ({
    key: `block-${i}`,
    height: 100,
  }));
  const status = { key: "status", height: 40 };
  /** A block that comes in taller than the status row by over 32 px. */
  const next = { key: "block-10", height: 120 };
  const after = { key: "block-11", height: 100 };

  /** The list of `items`, at its end, and its scroller. */
  async function atEnd(items: Row[]) {
    const list = render(List, { items });
    const scroller = list.target.querySelector<HTMLElement>(".scroller")!;
    await vi.waitFor(() => expect(fromEnd(scroller)).toBe(0));
    // The virtualizer measures a row as the row mounts only after it.
    await settle();
    return { set: list.set, scroller, fromEnd: () => fromEnd(scroller) };
  }

  it("follows a row that takes the last one's place", async () => {
    const list = await atEnd([...blocks, status]);
    list.set({ items: [...blocks, next] });
    await vi.waitFor(() => expect(list.fromEnd()).toBe(0));
  });

  it("follows a row put before the last", async () => {
    const list = await atEnd([...blocks, status]);
    list.set({ items: [...blocks, next, status] });
    await vi.waitFor(() => expect(list.fromEnd()).toBe(0));
  });

  it("follows a row added after the last", async () => {
    const list = await atEnd([...blocks]);
    list.set({ items: [...blocks, next] });
    await vi.waitFor(() => expect(list.fromEnd()).toBe(0));
  });

  it("takes a scroll reported once it is gone", async () => {
    const target = document.body.appendChild(document.createElement("div"));
    const list = mount(List, { target, props: { items: blocks } });
    flushSync();
    const scroller = target.querySelector<HTMLElement>(".scroller")!;
    await unmount(list);
    // Svelte unsets the list's own reference to it a microtask later.
    await Promise.resolve();
    // Chrome can report a scroll a frame late, to an element that has left
    // the page by then.
    expect(() => scroller.dispatchEvent(new Event("scroll"))).not.toThrow();
  });

  it("goes back to its end as the page shows, if it was there", async () => {
    const list = await atEnd([...blocks, status]);
    page.hide();
    // It follows the first, but never hears that it scrolled, so it takes
    // itself to be short of the end and doesn't follow the second.
    list.set({ items: [...blocks, next] });
    list.set({ items: [...blocks, next, after] });
    expect(list.fromEnd()).toBeGreaterThan(0);

    page.show();
    await vi.waitFor(() => expect(list.fromEnd()).toBe(0));
  });

  it("stays where it was as the page shows, if scrolled up", async () => {
    const list = await atEnd([...blocks]);
    list.scroller.scrollTop = 100;
    await settle();
    page.hide();
    list.set({ items: [...blocks, next] });
    const top = list.scroller.scrollTop;

    page.show();
    await settle();
    expect(list.scroller.scrollTop).toBe(top);
  });
});

/** Chat `c`, of 20 replies, on its home. */
const home: HomeView = {
  id: "h",
  name: "Cloud",
  kind: "cloud",
  state: { kind: "online", computer: "ready" },
  selected: true,
  disk: null,
  deletion: null,
  sandbox: null,
  update: null,
  files_gone_before: null,
  connections: [],
  connectors: [],
  connect: { can: null, flow: null, listed: null },
  new_chat: { kind: "plain", suggestions: [] },
  files: {
    folder: null,
    file: null,
    changes_files: false,
    has_trash: false,
    trash: null,
  },
  memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
  level: null,
  enclave: null,
};
const chat: ChatView = {
  id: "c",
  home: "h",
  title: "Notes",
  model: null,
  run: "idle",
  model_quiet: false,
  cost: null,
  waiting_since: null,
  pending: false,
  held: true,
  browser: false,
  bot: null,
  level: null,
};
const replies = Array.from(
  { length: 20 },
  (_, i): Block => ({
    key: `a${i}`,
    at: null,
    content: {
      kind: "assistant",
      node: `a${i}`,
      markdown: [{ kind: "paragraph", inlines: [{ kind: "text", text: "" }] }],
      streaming: false,
      model: "",
      branches: null,
    },
  }),
);
const sent: Block = {
  key: "u",
  at: null,
  content: {
    kind: "user",
    node: "u",
    text: "And another",
    shown: [
      { kind: "paragraph", inlines: [{ kind: "text", text: "And another" }] },
    ],
    attachments: [],
    mine: true,
    routine: null,
    continues: false,
    branches: null,
    cost: null,
  },
};

describe("a message the user sends", () => {
  afterEach(() => {
    views.chat = null;
    views.blocks = NO_BLOCKS;
  });

  it.each([BLOCK, 10 * BLOCK])(
    "goes to the end from %i px up, where the list follows it",
    async (up) => {
      views.homes = [home];
      views.credits = creditsView(null);
      views.chat = chat;
      views.blocks = { chat: chat.id, items: replies };
      const shown = render(ChatPage, { routed: chat.id });
      const scroller = shown.target.querySelector<HTMLElement>(".scroller")!;
      await vi.waitFor(() => expect(fromEnd(scroller)).toBe(0));
      await settle();
      scroller.scrollTop -= up;
      await settle();
      expect(fromEnd(scroller)).toBeGreaterThan(0);

      shown.fill(BOX, "And another");
      shown.submit();
      // The core puts the message in the chat as the send goes out.
      views.blocks = { chat: chat.id, items: [...replies, sent] };
      // The rows follow the scroll a task after it.
      const last = () => scroller.querySelector(".window > li:last-child");
      await vi.waitFor(() => {
        expect(fromEnd(scroller)).toBe(0);
        expect(last()?.textContent).toContain("And another");
      });
    },
  );

  it("as a new chat's first, shows before the address names the chat", async () => {
    views.homes = [home];
    views.credits = creditsView(null);
    // The chat the core still has open as the page comes to a new chat.
    views.chat = chat;
    views.blocks = { chat: chat.id, items: replies };
    const shown = render(ChatPage, {});
    const title = () => shown.target.querySelector("h1")?.textContent;
    expect(title()).toBe("New chat");
    const box = shown.target.querySelector(BOX);

    // The core answers the page's ask for none.
    views.chat = null;
    views.blocks = NO_BLOCKS;
    flushSync();
    shown.fill(BOX, "And another");
    shown.submit();
    // The core opens the chat the send makes.
    const made = { ...chat, id: "made", title: "And another", pending: true };
    views.chat = made;
    views.blocks = { chat: made.id, items: [sent] };
    flushSync();
    expect(title()).toBe("And another");
    expect(shown.target.querySelector(".welcome")).toBeNull();
    expect(shown.target.querySelector(BOX)).toBe(box);
    const scroller = shown.target.querySelector<HTMLElement>(".scroller")!;
    await vi.waitFor(() =>
      expect(scroller.textContent).toContain("And another"),
    );
  });
});

describe("a search hit's message", () => {
  /** Where block `a5` starts, less the space the list leaves above it. */
  const A5 = 5 * BLOCK;

  afterEach(() => {
    views.chat = null;
    views.blocks = NO_BLOCKS;
    navigate("/", { replace: true });
  });

  /** Chat `c`'s page at `path`, as a hit's link opens it. */
  async function open(path: string) {
    navigate(path);
    views.homes = [home];
    views.credits = creditsView(null);
    views.chat = chat;
    views.blocks = { chat: chat.id, items: replies };
    const shown = render(ChatPage, { routed: chat.id });
    const scroller = shown.target.querySelector<HTMLElement>(".scroller")!;
    await settle();
    /** The index of the row that shows marked, if any. */
    const marked = () =>
      scroller.querySelector(".window > li.marked")?.getAttribute("data-index");
    return { ...shown, scroller, marked };
  }

  it("opens the chat at the block, marked for a moment", async () => {
    const page = await open(chatPath(chat.id, "a5"));
    await vi.waitFor(() => expect(page.scroller.scrollTop).toBe(A5));
    expect(page.marked()).toBe("5");
    // The way back to the latest shows, as for a person scrolled up.
    expect(page.target.querySelector(".jump")).not.toBeNull();
    await vi.waitFor(() => expect(page.marked()).toBeUndefined(), {
      timeout: 3000,
    });
  });

  it("opens the chat at its end for a block it hasn't", async () => {
    const page = await open(chatPath(chat.id, "gone"));
    await vi.waitFor(() => expect(fromEnd(page.scroller)).toBe(0));
    expect(page.marked()).toBeUndefined();
    expect(location.hash).toBe("");
  });

  it("goes to the block in the chat already open", async () => {
    const page = await open(chatPath(chat.id));
    await vi.waitFor(() => expect(fromEnd(page.scroller)).toBe(0));
    navigate(chatPath(chat.id, "a5"));
    flushSync();
    await settle();
    expect(page.scroller.scrollTop).toBe(A5);
    expect(page.marked()).toBe("5");
  });

  it("goes there once: not again as blocks stream, nor at a reload", async () => {
    const page = await open(chatPath(chat.id, "a5"));
    await vi.waitFor(() => expect(page.scroller.scrollTop).toBe(A5));
    expect(location.hash).toBe("");
    page.scroller.scrollTop = A5 + BLOCK;
    await settle();

    // A block that streams in neither moves the view nor jumps again.
    views.blocks = { chat: chat.id, items: [...replies, sent] };
    flushSync();
    await settle();
    expect(page.scroller.scrollTop).toBe(A5 + BLOCK);

    // At a reload the address has no fragment.
    const again = render(ChatPage, { routed: chat.id });
    const scroller = again.target.querySelector<HTMLElement>(".scroller")!;
    await vi.waitFor(() => expect(fromEnd(scroller)).toBe(0));
  });
});

describe("a switch of versions", () => {
  /** Where block 10 starts, less the space the list leaves above it. */
  const TENTH = 10 * BLOCK;
  const message = (node: string, branches: Branches | null = null): Block => ({
    ...sent,
    key: node,
    content: { ...sent.content, node, branches } as Block["content"],
  });
  /** A turn of six replies, `version`, the last with `branches`. */
  const turn = (version: string, branches: Branches | null = null) =>
    Array.from({ length: 6 }, (_, i): Block => {
      const reply = replies[i];
      const key = `${version}${i}`;
      const last = i === 5 ? branches : null;
      const content = { ...reply.content, node: key, branches: last };
      return { ...reply, key, content } as Block;
    });
  const of = (index: number, previous: string | null, next: string | null) => ({
    index,
    count: 2,
    previous,
    next,
  });

  afterEach(() => {
    views.chat = null;
    views.blocks = NO_BLOCKS;
  });

  /** Chat `c`'s page of `items`, at its end. */
  async function open(items: Block[]) {
    views.homes = [home];
    views.credits = creditsView(null);
    views.chat = chat;
    views.blocks = { chat: chat.id, items };
    const shown = render(ChatPage, { routed: chat.id });
    const scroller = shown.target.querySelector<HTMLElement>(".scroller")!;
    await vi.waitFor(() => expect(fromEnd(scroller)).toBe(0));
    await settle();
    const press = (label: string) =>
      scroller
        .querySelector<HTMLButtonElement>(`[aria-label='${label}']`)
        ?.click();
    return { ...shown, scroller, press };
  }

  /** Shows `items` as the core does once the switch is made. */
  async function switched(items: Block[]) {
    views.blocks = { chat: chat.id, items };
    flushSync();
    await settle();
  }

  it("shows an answer's message at the top, unmarked", async () => {
    const before = replies.slice(0, 10);
    const page = await open([
      ...before,
      message("m"),
      ...turn("y", of(1, "x0", null)),
    ]);
    page.press("Previous version");
    await switched([...before, message("m"), ...turn("x", of(0, null, "y0"))]);
    expect(page.scroller.scrollTop).toBe(TENTH);
    expect(page.scroller.querySelector(".marked")).toBeNull();
  });

  it("shows the first message's edit at the top", async () => {
    const page = await open([message("m1", of(1, "m0", null)), ...turn("y")]);
    page.scroller.scrollTop = 0;
    await settle();
    page.press("Previous version");
    await switched([message("m0", of(0, null, "m1")), ...turn("x")]);
    expect(page.scroller.scrollTop).toBe(0);
  });

  it("shows a later message's edit at the top", async () => {
    const before = replies.slice(0, 10);
    const page = await open([
      ...before,
      message("m1", of(1, "m0", null)),
      ...turn("y"),
    ]);
    page.scroller.scrollTop = TENTH - BLOCK;
    await settle();
    page.press("Previous version");
    await switched([...before, message("m0", of(0, null, "m1")), ...turn("x")]);
    expect(page.scroller.scrollTop).toBe(TENTH);
  });

  it("forgets a switch the core drops as the turn opens", async () => {
    const before = replies.slice(0, 10);
    const page = await open([
      ...before,
      message("m"),
      ...turn("y", of(1, "x0", null)),
    ]);
    page.press("Previous version");
    // The turn opened before the switch reached the core, which sent nothing.
    views.chat = { ...chat, run: "thinking" };
    await switched([...before, message("m"), ...turn("y", of(1, null, null))]);
    views.chat = chat;
    await switched([...before, message("m"), ...turn("y", of(1, "x0", null))]);
    // The version shows later, as by another device's switch: the list stays
    // at its end.
    await switched([...before, message("m"), ...turn("x", of(0, null, "y0"))]);
    expect(fromEnd(page.scroller)).toBe(0);
  });

  it("waits for the version, as blocks stream before it", async () => {
    const before = replies.slice(0, 10);
    const page = await open([
      ...before,
      message("m"),
      ...turn("y", of(1, "x0", null)),
    ]);
    page.press("Previous version");
    await switched([...before, message("m"), ...turn("y", of(1, "x0", null))]);
    expect(fromEnd(page.scroller)).toBe(0);
    await switched([...before, message("m"), ...turn("x", of(0, null, "y0"))]);
    expect(page.scroller.scrollTop).toBe(TENTH);
  });
});
