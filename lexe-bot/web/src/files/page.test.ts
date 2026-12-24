// @vitest-environment happy-dom

// happy-dom has no sandbox and no content security policy, so these check
// only the client's side of the frame: what it hands over, and what it takes.

import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  ChatView,
  FileView,
  HomeView,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { navigate, router, takeFragment } from "../lib/router.svelte";
import * as client from "../lib/views.svelte";
import { views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import { openPage } from "./openPage";
import PageDialog from "./PageDialog.svelte";
import PageView from "./PageView.svelte";
import {
  Flood,
  type FrameMessage,
  frameMessage,
  handOver,
  MAX_LINK,
  pageName,
} from "./page";

type HappyDom = {
  happyDOM: {
    setURL(url: string): void;
    setViewport(viewport: { width: number }): void;
  };
};
const { happyDOM } = window as unknown as HappyDom;
const originalWidth = window.innerWidth;
const ORIGIN = location.origin;

/** Moves the test's window to `url`, a new page load. */
function setUrl(url: string) {
  happyDOM.setURL(url);
}

afterEach(() => {
  document.documentElement.style.removeProperty("font-size");
  views.homes = [];
  views.chat = null;
  happyDOM.setViewport({ width: originalWidth });
  views.session = null;
  vi.restoreAllMocks();
  vi.useRealTimers();
  setUrl(ORIGIN);
});

describe("frameMessage", () => {
  it("takes a link off this site, Escape, and a count of scripts", () => {
    expect(frameMessage({ kind: "escape" })).toEqual({ kind: "escape" });
    for (const count of [0, 3]) {
      const scripts = { kind: "scripts", count };
      expect(frameMessage(scripts)).toEqual(scripts);
    }
    for (const url of [
      "https://example.com/a?b#c",
      "http://example.com",
      "mailto:hi@example.com",
    ]) {
      expect(frameMessage({ kind: "link", url })).toEqual({
        kind: "link",
        url: new URL(url).href,
      });
    }
    const longest = `https://example.com/${"a".repeat(MAX_LINK - 20)}`;
    expect(longest).toHaveLength(MAX_LINK);
    expect(frameMessage({ kind: "link", url: longest })?.kind).toBe("link");
  });

  it("drops every other shape", () => {
    const refused = [
      null,
      "escape",
      ["escape"],
      { kind: "ready" },
      { kind: "Escape" },
      { kind: "link" },
      { kind: "link", url: 5 },
      { kind: "link", url: "javascript:alert(1)" },
      { kind: "link", url: "data:text/html,hi" },
      { kind: "link", url: "blob:https://example.com/1" },
      { kind: "scripts" },
      { kind: "scripts", count: -1 },
      { kind: "scripts", count: 1.5 },
      { kind: "scripts", count: "2" },
      { kind: "scripts", count: Number.NaN },
      { kind: "scripts", count: 2 ** 53 },
      { kind: "link", url: "/files/h" },
      { kind: "link", url: `${location.origin}/settings` },
      { kind: "link", url: "https://bank.example@evil.example" },
      { kind: "link", url: `https://example.com/${"a".repeat(MAX_LINK)}` },
    ];
    for (const data of refused) expect(frameMessage(data)).toBeNull();
  });

  it("refuses a link to any host of this site, by any scheme or port", () => {
    setUrl("https://app.lexe.bot/chat/c");
    for (const url of [
      "http://app.lexe.bot/add#secret",
      "https://app.lexe.bot:8443/",
      "https://APP.lexe.bot./settings",
      "http://lexe.bot",
      "https://www.lexe.bot/add",
      "https://a.b.lexe.bot",
    ]) {
      expect(frameMessage({ kind: "link", url }), url).toBeNull();
    }
    for (const url of [
      "https://lexe.app",
      "https://notlexe.bot",
      "https://lexe.bot.example.com",
      "mailto:hi@lexe.bot",
    ]) {
      expect(frameMessage({ kind: "link", url })?.kind, url).toBe("link");
    }

    // An address or a one-label host is the site alone.
    setUrl("http://127.0.0.1:3300/");
    const loopback = { kind: "link", url: "http://127.0.0.1:47310/" };
    expect(frameMessage(loopback)).toBeNull();
    const other = { kind: "link", url: "http://127.0.0.2/" };
    expect(frameMessage(other)?.kind).toBe("link");
    setUrl("http://localhost:3300/");
    expect(frameMessage({ kind: "link", url: "http://localhost./" })).toBe(
      null,
    );
  });
});

describe("pageName", () => {
  it("drops control and format characters, and cuts a long name", () => {
    expect(pageName("deck.html")).toBe("deck.html");
    expect(pageName("a\u202Elmth.exe\u0000\u200B\u2028b.html")).toBe(
      "almth.exeb.html",
    );
    const long = pageName(`${"a".repeat(100)}.html`);
    expect([...long]).toHaveLength(60);
    expect(long).toMatch(/^a+…a+\.html$/);
  });
});

describe("Flood", () => {
  it("takes five a second, and not those it drops", () => {
    const flood = new Flood();
    const taken = [0, 100, 200, 300, 400, 500, 999, 1000, 1100, 1200];
    expect(taken.map((at) => flood.allows(at))).toEqual([
      true,
      true,
      true,
      true,
      true,
      false,
      false,
      true,
      true,
      true,
    ]);
  });
});

/**
 * Gives `frame` a stand-in window, which records each message it gets, and a
 * way to post one as if from `from` at `origin`.
 */
function standIn(frame = document.createElement("iframe")) {
  const window = { postMessage: vi.fn() };
  Object.defineProperty(frame, "contentWindow", { value: window });
  const post = (data: unknown, from: object = window, origin = "null") => {
    const source = from as MessageEventSource;
    dispatchEvent(new MessageEvent("message", { data, origin, source }));
    flushSync();
  };
  return { frame, window, post };
}

describe("handOver", () => {
  it("hands the page over once, after the frame's own ready", () => {
    const { frame, window, post } = standIn();
    const told: FrameMessage[] = [];
    const stop = handOver(frame, "<p>Hi</p>", (m) => told.push(m));

    // Another window's, a ready from this site, and another shape.
    post({ kind: "ready" }, {});
    post({ kind: "ready" }, window, location.origin);
    post({ kind: "escape" });
    expect(window.postMessage).not.toHaveBeenCalled();

    post({ kind: "ready" });
    post({ kind: "ready" });
    expect(window.postMessage).toHaveBeenCalledOnce();
    expect(window.postMessage).toHaveBeenCalledWith("<p>Hi</p>", "*");

    post({ kind: "escape" });
    post({ kind: "escape" }, {});
    expect(told).toEqual([{ kind: "escape" }]);
    stop();
    post({ kind: "escape" });
    expect(told).toHaveLength(1);
  });

  it("takes a few messages a second, whatever their shape", () => {
    const { frame, post } = standIn();
    const told: FrameMessage[] = [];
    const stop = handOver(frame, "", (m) => told.push(m));
    post({ kind: "ready" });
    for (let i = 0; i < 3; i++) post({ kind: "nonsense" });
    for (let i = 0; i < 10; i++) post({ kind: "escape" });
    expect(told).toHaveLength(2);
    stop();
  });

  it("takes a count of scripts once", () => {
    const { frame, post } = standIn();
    const told: FrameMessage[] = [];
    const stop = handOver(frame, "", (m) => told.push(m));
    post({ kind: "ready" });
    post({ kind: "scripts", count: 2 });
    post({ kind: "scripts", count: 0 });
    expect(told).toEqual([{ kind: "scripts", count: 2 }]);
    stop();
  });
});

describe("the page's viewer", () => {
  const page: HomeView = {
    id: "h",
    files: {
      file: {
        // A Cloud home answers the path without its `~/`.
        path: "deck.html",
        asked_path: "~/deck.html",
        name: "deck.html",
        state: { kind: "text", size: 9, text: "<p>Hi</p>", markdown: null },
        copy: null,
        newer: null,
      },
    },
  } as unknown as HomeView;

  function follow(
    path: string,
    chat: string | null = "ab",
    initial: Partial<FileView> = {},
  ) {
    const send = vi.spyOn(client, "dispatch");
    const file = { ...page.files.file!, asked_path: path, page_chat: chat };
    const home = {
      ...page,
      name: "Cloud",
      kind: path.startsWith("~/lexebot/") ? "machine" : "cloud",
      state: { kind: "online" },
    } as HomeView;
    function show(change: Partial<FileView> = {}, on = home) {
      views.homes = [
        { ...on, files: { ...page.files, file: { ...file, ...change } } },
      ];
      flushSync();
    }
    show(initial);
    const viewer = render(PageView, { home: "h", path, chat, onclose() {} });
    const frame = () => viewer.target.querySelector("iframe");
    return { ...viewer, frame, show, send, home, file };
  }

  it.each(["~/deck.html", "./deck.html", "~/lexebot/artifacts/deck.html"])(
    "keeps identical text for %s without starting another read",
    (path) => {
      const { send, frame, show, text } = follow(path);
      const original = frame();
      expect(original).toBeTruthy();
      show({ newer: "changed" });
      expect(text()).toContain("This file has changed.");
      show({ refresh_error: "Try a manual refresh." });
      expect(text()).toContain("Try a manual refresh.");
      show();
      expect(frame()).toBe(original);
      expect(text()).not.toContain("Updated");
      expect(text()).not.toContain("Try a manual refresh.");
      expect(send).not.toHaveBeenCalled();
    },
  );

  it.each([
    { kind: "binary", size: 1, data: "/w==" },
    { kind: "too_large", size: 9, limit: 8 },
  ] as const)("ignores other reads before a $kind answer", (state) => {
    const { frame, show, text, home } = follow("~/deck.html", "ab", {
      page_chat: null,
    });
    function loading() {
      expect(frame()).toBeNull();
      expect(text()).toContain("Loading");
      expect(text()).not.toContain("Download");
    }
    loading();
    show({ page_chat: "cd" });
    loading();
    show({ asked_path: "./deck.html" });
    loading();
    show({}, { ...home, id: "other" });
    loading();
    show({ state: { kind: "loading" } });
    loading();
    show({ state });
    expect(text()).toContain("Open in Files");
    expect(text()).not.toContain("Download");
    expect(frame()).toBeNull();
  });

  it("resets the link and scripts and marks only changed text briefly", () => {
    vi.useFakeTimers();
    const { send, frame, show, text, file } = follow("~/deck.html");
    const original = frame()!;
    const { post } = standIn(original);
    post({ kind: "ready" });
    post({ kind: "link", url: "https://example.org/" });
    post({ kind: "scripts", count: 1 });
    show();
    expect(text()).toContain("This page links to");
    expect(text()).toContain("Download it");
    if (file.state.kind !== "text") throw Error("Expected a text file");
    const changed = { ...file.state, text: "<p>New</p>" };
    show({ state: changed });
    expect(frame()).toBeTruthy();
    expect(frame()).not.toBe(original);
    expect(text()).toContain("Updated");
    expect(text()).not.toContain("This page links to");
    expect(text()).not.toContain("Download it");
    post({ kind: "link", url: "https://example.org/late" });
    vi.advanceTimersByTime(3000);
    flushSync();
    show({ state: changed });
    expect(text()).not.toContain("Updated");
    expect(text()).not.toContain("This page links to");
    expect(send).not.toHaveBeenCalled();
  });

  it("keeps the copy through sleep, removal and failed manual retries", () => {
    const { send, frame, show, text, click, home } = follow("~/deck.html");
    const original = frame();
    show(
      { copy: { matched_at: 1 } },
      {
        ...home,
        state: { kind: "asleep" },
      },
    );
    expect(text()).toContain("Cloud is asleep.");
    expect(text()).toContain("This is your copy");
    show({ newer: "gone" });
    expect(text()).toContain("This file is no longer there.");
    expect(send).not.toHaveBeenCalled();
    click("Try again");
    show();
    // Another Gone can supersede the pending read without a refresh error.
    show({ newer: "gone" });
    expect(text()).toContain("This file is no longer there.");
    expect(frame()).toBe(original);
    click("Try again");
    show({ refresh_error: "File missing." });
    expect(text()).toContain("File missing.");
    expect(frame()).toBe(original);
    click("Try again");
    show({ refresh_error: "This file is now too large to show." });
    expect(text()).toContain("too large");
    expect(frame()).toBe(original);
    show();
    expect(text()).not.toContain("too large");
    expect(send).toHaveBeenCalledTimes(3);
    expect(send).toHaveBeenCalledWith({
      kind: "open_page",
      home: "h",
      path: "~/deck.html",
    });
  });

  it("shows an offline home through a queued retry and reconnect", () => {
    const path = "~/lexebot/artifacts/deck.html";
    const { send, frame, show, text, click, home } = follow(path);
    const original = frame();
    const offline = {
      ...home,
      name: "Laptop",
      state: { kind: "offline" as const },
    };
    show({ refresh_error: "The connection broke." }, offline);
    expect(text()).toContain("The connection broke.");
    expect(text()).toContain("Laptop is offline.");
    click("Try again");
    show({}, offline);
    expect(text()).toContain("Laptop is offline.");
    expect(text()).not.toContain("The connection broke.");
    expect(frame()).toBe(original);
    show({}, { ...offline, state: { kind: "connecting" } });
    expect(text()).toContain("Connecting to Laptop");
    show();
    expect(text()).not.toContain("Connecting to Laptop");
    expect(frame()).toBe(original);
    expect(send).toHaveBeenCalledExactlyOnceWith({
      kind: "open_page",
      home: "h",
      path,
    });
  });

  it("leaves the choice to refresh in Files", () => {
    const { send, show, frame, text } = follow("deck.html", null, {
      page_chat: "ab",
    });
    expect(frame()).toBeNull();
    show({ newer: "changed" });
    expect(frame()).toBeTruthy();
    expect(text()).not.toContain("Try again");
    expect(send).not.toHaveBeenCalled();
  });

  it("opens a link the page asks for only once it has shown a second", () => {
    vi.useFakeTimers();
    views.homes = [page];
    const onclose = vi.fn();
    const { target, text, control } = render(PageView, {
      home: "h",
      path: "~/deck.html",
      onclose,
    });
    expect(target.querySelector(".name")?.textContent).toBe("Page deck.html");
    expect(target.querySelector(".name bdi")?.textContent).toBe("deck.html");
    expect(text()).toContain("Made by your agent. Its own scripts are off");

    const frame = target.querySelector("iframe")!;
    expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
    expect(frame.getAttribute("src")).toBe("/frame.html");
    expect(frame.getAttribute("title")).toBe("Page deck.html");
    expect(frame.hasAttribute("allow")).toBe(false);
    const { post } = standIn(frame);
    post({ kind: "ready" });
    const off = "Download it to open it with them.";
    post({ kind: "scripts", count: 0 });
    expect(text()).not.toContain(off);
    post({ kind: "link", url: "https://example.com/a" });
    expect(text()).toContain("This page links to: https://example.com/a");
    expect(control("Open").hasAttribute("href")).toBe(false);
    vi.advanceTimersByTime(1000);
    flushSync();
    const open = control("Open");
    expect(open.getAttribute("href")).toBe("https://example.com/a");
    expect(open.getAttribute("target")).toBe("_blank");
    expect(open.getAttribute("rel")).toBe("noopener noreferrer nofollow");

    // A new address waits anew.
    post({ kind: "link", url: "https://example.com/b" });
    expect(control("Open").hasAttribute("href")).toBe(false);

    post({ kind: "escape" });
    expect(onclose).toHaveBeenCalledOnce();
  });

  it("keeps the whole address available to the keyboard before Open", () => {
    vi.useFakeTimers();
    views.homes = [page];
    const { target, control } = render(PageView, {
      home: "h",
      path: "~/deck.html",
      onclose() {},
    });
    const { post } = standIn(target.querySelector("iframe")!);
    post({ kind: "ready" });
    const url = `https://example.org/?q=${"W".repeat(1300)}`;
    post({ kind: "link", url });
    const address = target.querySelector<HTMLElement>(".address")!;
    expect(address.tabIndex).toBe(0);
    expect(address.textContent).toContain(url);
    vi.advanceTimersByTime(1000);
    flushSync();
    expect(control("Open").getAttribute("href")).toBe(url);
  });

  it("says when the frame removed the page's own scripts", () => {
    views.homes = [page];
    const { target, text } = render(PageView, {
      home: "h",
      path: "~/deck.html",
      onclose: () => {},
    });
    const { post } = standIn(target.querySelector("iframe")!);
    post({ kind: "ready" });
    post({ kind: "scripts", count: 2 });
    expect(text()).toContain(
      "This page's own scripts are off here. Download it to open it with them.",
    );
  });

  it("opens Files at the path the home answered", () => {
    const file = {
      path: "pages/deck.html",
      asked_path: "~/pages/deck.html",
      name: "deck.html",
      state: { kind: "too_large", size: 9, limit: 8 },
      copy: null,
      newer: null,
    };
    views.homes = [{ id: "h", files: { file } } as unknown as HomeView];
    const { control } = render(PageView, {
      home: "h",
      path: "~/pages/deck.html",
      onclose: () => {},
    });
    expect(control("Open in Files").getAttribute("href")).toBe(
      "/files/h?path=pages&file=pages/deck.html",
    );
  });
});

describe("a page over the app", () => {
  const dialog = () => document.querySelector("dialog.page-dialog");

  it("keeps the Files selection and lets other dialogs hear history", async () => {
    views.session = { kind: "ready", account: { number: "1" } } as SessionView;
    render(PageDialog, {});
    views.homes = [{ id: "h", files: { file: null } } as unknown as HomeView];
    navigate("/files/aa?file=a.html", { back: "/chat/c" });
    const at = location.href;
    const length = history.length;
    const under = vi.fn();
    addEventListener("popstate", under);

    const send = vi.spyOn(client, "dispatch");
    openPage("h", "~/a.html");
    flushSync();
    expect(dialog()?.getAttribute("aria-label")).toBe("Page a.html");
    expect(history.length).toBe(length + 1);
    expect(location.href).toBe(at);
    expect(history.state).toMatchObject({ back: "/chat/c" });

    // Back closes it, and Forward opens it again.
    history.back();
    await vi.waitFor(() => expect(dialog()).toBeNull());
    history.forward();
    await vi.waitFor(() => expect(dialog()).not.toBeNull());
    flushSync();
    expect(under).toHaveBeenCalledTimes(2);

    // Its Close takes the step away.
    dialog()!.querySelector<HTMLElement>("[aria-label='Close']")!.click();
    await vi.waitFor(() => expect(history.state?.page).toBeUndefined());
    expect(dialog()).toBeNull();
    expect(location.href).toBe(at);
    expect(under).toHaveBeenCalledTimes(3);
    expect(send).not.toHaveBeenCalled();
    removeEventListener("popstate", under);
  });
});

describe("a page beside its chat", () => {
  const session = { kind: "ready", account: { number: "1" } } as SessionView;
  const chat = { id: "ab", home: "h" } as ChatView;
  const path = "~/a #&/deck.html";
  function show(width = 1440) {
    happyDOM.setViewport({ width });
    views.session = session;
    views.chat = chat;
    views.homes = [
      {
        id: "h",
        state: { kind: "online" },
        files: {
          file: {
            asked_path: path,
            page_chat: chat.id,
            path,
            name: "deck.html",
            state: { kind: "text", text: "Hello" },
          },
        },
      } as unknown as HomeView,
    ];
    navigate("/chat/ab");
    const shown = render(PageDialog, {});
    const resize = (width: number) => {
      happyDOM.setViewport({ width });
      flushSync();
    };
    openPage("h", path);
    flushSync();
    return { ...shown, resize };
  }

  it.each([
    [16, 1099, false],
    [16, 1100, true],
    [32, 1100, false],
    [32, 2175, false],
    [32, 2176, true],
  ] as const)("at %ipx text and %ipx wide, pane is %s", (font, width, pane) => {
    // happy-dom measures em in a media query by the root font size.
    document.documentElement.style.fontSize = `${font}px`;
    const { target } = show(width);
    expect(!!target.querySelector(".page-dialog.pane")).toBe(pane);
  });

  it.each(["frame", "draft", "button"])(
    "keeps focus on the %s through replacement and handover",
    (where) => {
      const send = vi.spyOn(client, "dispatch");
      const { target, control } = show();
      expect(send).toHaveBeenCalledExactlyOnceWith({
        kind: "open_page",
        home: "h",
        path,
      });
      const frame = target.querySelector("iframe")!;
      const draft = target.appendChild(document.createElement("textarea"));
      const button = control("Source");
      const home = views.homes[0];
      const file = home.files.file!;
      views.homes = [
        { ...home, files: { ...home.files, file: { ...file, newer: "gone" } } },
      ];
      flushSync();
      const focused =
        where === "frame" ? frame : where === "draft" ? draft : button;
      focused.focus();
      expect(document.activeElement).toBe(focused);
      if (file.state.kind !== "text") throw Error("Expected text");
      const next = { ...file, state: { ...file.state, text: "New" } };
      views.homes = [{ ...home, files: { ...home.files, file: next } }];
      flushSync();
      const replacement = target.querySelector("iframe")!;
      expect(replacement).not.toBe(frame);
      standIn(replacement).post({ kind: "ready" });
      expect(document.activeElement).toBe(
        where === "frame" ? replacement : focused,
      );
    },
  );

  it.each(["address", "Open", "status", "retry", "failed open"])(
    "keeps Escape working when the focused %s disappears",
    (where) => {
      vi.useFakeTimers();
      const { target, control } = show();
      const composer = target.appendChild(document.createElement("div"));
      composer.className = "composer";
      const box = composer.appendChild(document.createElement("textarea"));
      const home = views.homes[0];
      const file = home.files.file!;
      if (file.state.kind !== "text") throw Error("Expected text");
      const update = (change: Partial<FileView>) => {
        views.homes = [
          { ...home, files: { ...home.files, file: { ...file, ...change } } },
        ];
        flushSync();
      };
      if (where === "address" || where === "Open") {
        const { post } = standIn(target.querySelector("iframe")!);
        post({ kind: "ready" });
        post({ kind: "link", url: "https://example.org/" });
        vi.advanceTimersByTime(1000);
        flushSync();
        const focused =
          where === "Open"
            ? control("Open")
            : target.querySelector<HTMLElement>(".address")!;
        focused.focus();
        expect(document.activeElement).toBe(focused);
        update({ state: { ...file.state, text: "Changed" } });
      } else {
        const failed = where === "failed open";
        update(
          failed
            ? { state: { kind: "failed", why: "Missing" } }
            : { newer: "gone" },
        );
        const focused =
          where === "status"
            ? target.querySelector<HTMLElement>(".message")!
            : control("Try again");
        focused.focus();
        expect(document.activeElement).toBe(focused);
        if (where !== "status") focused.click();
        update(failed ? { state: { kind: "loading" } } : {});
      }
      expect(document.activeElement).toBe(
        target.querySelector('[aria-label="Close"]'),
      );
      document.activeElement!.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      );
      expect(document.activeElement).toBe(box);
    },
  );

  it("keeps the frame through Full size, Escape and a resize", () => {
    const { target, click, resize } = show(390);
    resize(1440);
    const dialog = target.querySelector("dialog")!;
    const frame = target.querySelector("iframe")!;
    const { post } = standIn(frame);
    const composer = document.createElement("div");
    composer.className = "composer";
    const box = composer.appendChild(document.createElement("textarea"));
    document.body.append(composer);
    box.focus();
    post({ kind: "ready" });
    expect(document.activeElement).toBe(box);
    expect(dialog.classList.contains("pane")).toBe(true);
    const length = history.length;
    click("Full size");
    expect(dialog.classList.contains("pane")).toBe(false);
    post({ kind: "escape" });
    expect(dialog.classList.contains("pane")).toBe(true);
    post({ kind: "escape" });
    expect(document.activeElement).toBe(box);
    resize(390);
    expect(dialog.classList.contains("pane")).toBe(false);
    resize(1440);
    expect(dialog.classList.contains("pane")).toBe(true);
    expect(target.querySelector("iframe")).toBe(frame);
    expect(history.length).toBe(length);
  });

  it("shares one step between files and keeps block jumps separate", async () => {
    const { target } = show();
    const length = history.length;
    expect(location.hash).toBe("#page=~/a%20%23%26/deck.html");
    expect(location.search).toBe("");
    navigate("/chat/ab#block");
    expect(takeFragment()).toBe("block");
    expect(location.hash).toBe("#page=~/a%20%23%26/deck.html");
    openPage("h", "./next.html");
    flushSync();
    expect(target.querySelector("bdi")?.textContent).toBe("next.html");
    expect(target.querySelector("iframe")).toBeNull();
    expect(history.length).toBe(length);
    history.back();
    await vi.waitFor(() => expect(target.querySelector("dialog")).toBeNull());
    expect(location.hash).toBe("");
    history.forward();
    await vi.waitFor(() =>
      expect(target.querySelector("bdi")?.textContent).toBe("next.html"),
    );
    expect(location.hash).toBe("#page=./next.html");
    navigate("/chat/c");
    flushSync();
    expect(router.lastViewer).toBeNull();
    expect(target.querySelector("dialog")).toBeNull();
    expect(location.pathname).toBe("/chat/c");
  });

  it.each(["locked", "signed_out", "account", "chat"])(
    "forgets the page on %s",
    (change) => {
      const { target } = show();
      if (change === "chat") views.chat = { ...chat, id: "c" };
      else if (change === "account")
        views.session = {
          kind: "ready",
          account: { number: "2" },
        } as SessionView;
      else views.session = { kind: change } as SessionView;
      flushSync();
      expect(target.querySelector("dialog")).toBeNull();
      expect(router.lastViewer).toBeNull();
      expect(location.hash).toBe("");
    },
  );
});
