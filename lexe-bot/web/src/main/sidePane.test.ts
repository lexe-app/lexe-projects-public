// @vitest-environment happy-dom
import { flushSync, tick } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  ChatView,
  HomeView,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { device } from "../lib/device.svelte";
import { chatPath, navigate } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import SidePane from "./SidePane.svelte";
import {
  guardTab,
  hidePanel,
  openTab,
  panelWidth,
  showPanel,
  tabsOf,
} from "./tabs.svelte";

type HappyDom = {
  happyDOM: { setViewport(viewport: { width: number }): void };
};
const { happyDOM } = window as unknown as HappyDom;
const originalWidth = window.innerWidth;

afterEach(() => {
  guardTab(null);
  document.documentElement.style.removeProperty("font-size");
  panelWidth.current = null;
  device.sidebarCollapsed = false;
  vi.restoreAllMocks();
  happyDOM.setViewport({ width: originalWidth });
  views.chat = null;
  views.homes = [];
  views.session = null;
});

/**
 * The page of chat `chat`, an id in hex as the address takes, `width` wide,
 * with the panel beside or over it.
 */
function show(chat: string, width = 1440) {
  happyDOM.setViewport({ width });
  views.session = { kind: "ready", account: { number: "1" } } as SessionView;
  views.homes = [
    {
      id: "h",
      state: { kind: "online" },
      files: { file: null },
    } as unknown as HomeView,
  ];
  views.chat = { id: chat, home: "h" } as ChatView;
  navigate(chatPath(chat));
  const shown = render(SidePane, {});
  const panel = () => document.querySelector("dialog.tabs-panel[open]");
  // Each tab's name, the one shown starred.
  const tabs = () =>
    [...document.querySelectorAll("dialog[open] [role=tab]")].map(
      (tab) =>
        `${tab.textContent?.trim()}${tab.getAttribute("aria-selected") === "true" ? "*" : ""}`,
    );
  // Opens the page at `path` in the tabs of the chat shown.
  const page = (path: string) => {
    openTab(views.chat!.id, { kind: "page", home: "h", path });
    flushSync();
  };
  // Presses the X of the tab named `name`.
  const close = (name: string) =>
    document
      .querySelector<HTMLElement>(`[aria-label='Close ${name}']`)!
      .click();
  return { ...shown, panel, tabs, page, close };
}

/** Chat `chat`'s page shown instead: its address first, then the chat. */
function switchTo(chat: string) {
  navigate(chatPath(chat));
  flushSync();
  views.chat = { id: chat, home: "h" } as ChatView;
  flushSync();
}

describe("the panel beside a chat", () => {
  it("closes a tab by its X or a middle click; the last hides the panel", async () => {
    const { panel, tabs, page, close, target } = show("a1");
    const composer = target.appendChild(document.createElement("div"));
    composer.className = "composer";
    const box = composer.appendChild(document.createElement("div"));
    box.role = "textbox";
    box.tabIndex = 0;
    page("~/a.html");
    page("~/b.html");
    page("~/c.html");
    expect(tabs()).toEqual(["a.html", "b.html", "c.html*"]);

    // Another tab's X leaves the one shown.
    close("b.html");
    await vi.waitFor(() => expect(tabs()).toEqual(["a.html", "c.html*"]));

    // The shown one's middle click shows the one before.
    const tab = document.querySelector("[aria-label='Close c.html']")!;
    tab.parentElement!.dispatchEvent(
      new MouseEvent("auxclick", {
        button: 1,
        bubbles: true,
        cancelable: true,
      }),
    );
    await vi.waitFor(() => expect(tabs()).toEqual(["a.html*"]));

    // The last one's X hides the panel, and the message box has the focus.
    close("a.html");
    await vi.waitFor(() => expect(panel()).toBeNull());
    expect(tabsOf("a1").tabs).toEqual([]);
    expect(document.activeElement).toBe(box);
  });

  it.each([
    [16, "open", 1099, false],
    [16, "open", 1100, true],
    [32, "open", 2175, false],
    [32, "open", 2176, true],
    [16, "collapsed", 879, false],
    [16, "collapsed", 880, true],
    [32, "collapsed", 1735, false],
    [32, "collapsed", 1736, true],
  ] as const)(
    "with text of %ipx, the sidebar %s and a window %ipx wide, has room: %s",
    async (font, sidebar, width, room) => {
      // happy-dom measures em by the root's font size as the query is made.
      document.documentElement.style.fontSize = `${font}px`;
      vi.resetModules();
      const { device } = await import("../lib/device.svelte");
      device.sidebarCollapsed = sidebar === "collapsed";
      const { wide } = await import("./tabs.svelte");
      happyDOM.setViewport({ width });
      expect(wide.current).toBe(room);
    },
  );

  it("hides as the sidebar opens in a window without room for both", () => {
    device.sidebarCollapsed = true;
    const { panel, tabs, page } = show("e5", 1000);
    page("~/a.html");
    expect(panel()?.classList.contains("pane")).toBe(true);

    device.sidebarCollapsed = false;
    flushSync();
    expect(panel()).toBeNull();

    // Collapsed again, it has the panel back, its tab kept.
    device.sidebarCollapsed = true;
    flushSync();
    expect(panel()?.classList.contains("pane")).toBe(true);
    expect(tabs()).toEqual(["a.html*"]);
  });

  it("hides the panel and keeps its tabs", () => {
    const { panel, tabs, page } = show("b2");
    page("~/a.html");
    page("~/b.html");
    page("~/a.html");
    expect(tabs()).toEqual(["a.html*", "b.html"]);
    const chatTabs = tabsOf("b2");

    hidePanel(chatTabs);
    flushSync();
    expect(panel()).toBeNull();
    showPanel(chatTabs);
    flushSync();
    expect(tabs()).toEqual(["a.html*", "b.html"]);
  });

  it("asks before the tab shown goes while an edit in it may be lost", async () => {
    const { tabs, page, click, close } = show("b4");
    page("~/a.html");
    page("~/b.html");
    let answer = false;
    const ask = vi.fn(async () => answer);
    guardTab(ask);

    // Kept, whether another tab is chosen, it closes or a link opens one.
    click("a.html");
    close("b.html");
    page("~/c.html");
    await vi.waitFor(() => expect(ask).toHaveBeenCalledTimes(3));
    await tick();
    expect(tabs()).toEqual(["a.html", "b.html*"]);

    // Another tab's X takes nothing from it, so asks nothing.
    close("a.html");
    await vi.waitFor(() => expect(tabs()).toEqual(["b.html*"]));
    expect(ask).toHaveBeenCalledTimes(3);

    answer = true;
    page("~/c.html");
    await vi.waitFor(() => expect(tabs()).toEqual(["b.html", "c.html*"]));
  });

  it("covers the chat as one step in the history, which Back takes away", async () => {
    const { panel, tabs, page } = show("b3", 390);
    const steps = history.length;
    page("~/a.html");
    page("~/b.html");
    expect(panel()?.classList.contains("pane")).toBe(false);
    expect(history.length).toBe(steps + 1);

    // Back hides it and keeps its tabs, which show again as they were.
    history.back();
    await vi.waitFor(() => expect(panel()).toBeNull());
    showPanel(tabsOf("b3"));
    flushSync();
    expect(tabs()).toEqual(["a.html", "b.html*"]);
    expect(history.length).toBe(steps + 1);
  });

  it("takes the width its handle sets; let go too narrow, it hides", () => {
    const { panel, page, target } = show("d1");
    page("~/a.html");
    // The layout happy-dom has not: the panel, 600px wide at first, and the
    // chat share 1200px.
    target.appendChild(document.createElement("main")).id = "main";
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        const width = panelWidth.current ?? 600;
        if (this.matches("dialog.tabs-panel")) return { width } as DOMRect;
        if (this.id === "main") return { width: 1200 - width } as DOMRect;
        return { width: 0 } as DOMRect;
      },
    );
    const handle = () =>
      document.querySelector<HTMLElement>("[role=separator]")!;
    const pointer = (type: string, clientX: number) => {
      handle().dispatchEvent(
        new PointerEvent(type, { bubbles: true, button: 0, clientX }),
      );
      flushSync();
    };
    const value = () => handle().getAttribute("aria-valuenow");

    // Pressed and let go, it changes nothing.
    pointer("pointerdown", 700);
    pointer("pointerup", 700);
    expect(panel()).not.toBeNull();
    expect(panelWidth.current).toBeNull();

    // Dragged left, the panel widens, as far as the chat keeps 360px.
    pointer("pointerdown", 700);
    pointer("pointermove", 600);
    expect(panelWidth.current).toBe(700);
    pointer("pointermove", 0);
    expect(panelWidth.current).toBe(840);
    pointer("pointermove", 600);
    pointer("pointerup", 600);
    expect(value()).toBe("700");

    // Taken over by the browser, a drag is undone.
    pointer("pointerdown", 600);
    pointer("pointermove", 900);
    expect(panelWidth.current).toBe(400);
    pointer("pointercancel", 900);
    expect(value()).toBe("700");

    // The arrow keys move it too: the chat keeps 360px, the panel 400px.
    const key = (key: string) => {
      handle().dispatchEvent(
        new KeyboardEvent("keydown", { bubbles: true, key }),
      );
      flushSync();
    };
    key("ArrowLeft");
    expect(panelWidth.current).toBe(716);
    key("ArrowRight");
    expect(panelWidth.current).toBe(700);
    for (let i = 0; i < 40; i++) key("ArrowRight");
    expect(panelWidth.current).toBe(400);
    expect(panel()).not.toBeNull();
    for (let i = 0; i < 40; i++) key("ArrowLeft");
    expect(panelWidth.current).toBe(840);
    for (let i = 0; i < 9; i++) key("ArrowRight");
    expect(panelWidth.current).toBe(696);

    // Dragged past 400px, it stays there. Let go where the pointer would
    // leave it under 240px, it hides, its tabs kept, at the width it had.
    pointer("pointerdown", 500);
    pointer("pointermove", 900);
    expect(panelWidth.current).toBe(400);
    expect(handle().classList).not.toContain("hides");
    pointer("pointermove", 1000);
    expect(panelWidth.current).toBe(400);
    expect(handle().classList).toContain("hides");
    pointer("pointerup", 1000);
    expect(panel()).toBeNull();
    expect(tabsOf("d1").tabs).toHaveLength(1);
    expect(panelWidth.current).toBe(696);
    showPanel(tabsOf("d1"));
    flushSync();
    expect(value()).toBe("696");
  });

  it("keeps each chat's tabs, for when it shows again", () => {
    const { panel, tabs, page } = show("c3");
    page("~/a.html");
    page("~/b.html");

    switchTo("c4");
    expect(panel()).toBeNull();
    page("~/c.html");
    expect(tabs()).toEqual(["c.html*"]);

    switchTo("c3");
    expect(tabs()).toEqual(["a.html", "b.html*"]);
  });
});
