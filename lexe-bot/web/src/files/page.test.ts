// @vitest-environment happy-dom

// happy-dom has no sandbox and no content security policy, so these check
// only the client's side of the frame: what it hands over, and what it takes.

import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { HomeView, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import { openPage } from "./openPage";
import PageView from "./PageView.svelte";
import {
  Flood,
  type FrameMessage,
  frameMessage,
  handOver,
  MAX_LINK,
  pageName,
} from "./page";

type HappyDom = { happyDOM: { setURL(url: string): void } };
const ORIGIN = location.origin;

/** Moves the test's window to `url`, a new page load. */
function setUrl(url: string) {
  (window as unknown as HappyDom).happyDOM.setURL(url);
}

afterEach(() => {
  views.homes = [];
  views.session = null;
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

  it("is a step of history that nothing under it hears", async () => {
    views.session = { kind: "ready" } as SessionView;
    views.homes = [{ id: "h", files: { file: null } } as unknown as HomeView];
    history.replaceState({ back: "/chat/c" }, "", "/files/h?file=a.html");
    const at = location.href;
    const length = history.length;
    const under = vi.fn();
    addEventListener("popstate", under);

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
    expect(under).not.toHaveBeenCalled();

    // Its Close takes the step away.
    dialog()!.querySelector<HTMLElement>("[aria-label='Close']")!.click();
    await vi.waitFor(() => expect(history.state?.page).toBeUndefined());
    expect(dialog()).toBeNull();
    expect(location.href).toBe(at);
    expect(under).not.toHaveBeenCalled();
    removeEventListener("popstate", under);
  });
});
