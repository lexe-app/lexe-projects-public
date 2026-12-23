// @vitest-environment happy-dom

// happy-dom has no sandbox and no content security policy, so these check
// only what the frame's script does with a page: what it removes, what it
// moves in, and what it tells the client. happy-dom parses neither an SVG's
// `<style>` or `<script>` nor MathML as a browser does, so only the escape
// tests in browsers cover those.

import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import chartScript from "../../../lexebot/src/skills/documents/chart.js?raw";
import frameScript from "../../public/frame/frame.js?raw";

/** What the frame told the client, in order. */
let told: unknown[];
/** The listeners the frame's script added to the window. */
let added: Parameters<typeof window.addEventListener>[];

beforeEach(() => {
  told = [];
  added = [];
  // The script runs in a frame, so its parent is the client. Here the
  // window is its own parent, so a message to it is what the client takes.
  vi.spyOn(window, "postMessage").mockImplementation((message) => {
    told.push(message);
  });
  const listen = window.addEventListener.bind(window);
  vi.spyOn(window, "addEventListener").mockImplementation((...args) => {
    added.push(args);
    listen(...args);
  });
  document.documentElement.getAttributeNames().forEach((name) => {
    document.documentElement.removeAttribute(name);
  });
  document.head.replaceChildren();
  document.body.replaceChildren();
  document.body.getAttributeNames().forEach((name) => {
    document.body.removeAttribute(name);
  });
});
afterEach(() => {
  for (const [type, listener, options] of added) {
    window.removeEventListener(type, listener, options);
  }
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Loads the frame's script, then posts `page` as the client does. */
function show(page: string) {
  load();
  post(page);
}
const load = () => new Function(frameScript)();
function post(data: unknown, source: unknown = window) {
  window.dispatchEvent(
    new MessageEvent("message", { data, source: source as Window }),
  );
}
const body = () => document.body.innerHTML;
const find = (selector: string) => document.querySelector(selector);

describe("the frame", () => {
  it("says it is ready, then takes one page from its parent alone", () => {
    load();
    expect(told).toEqual([{ kind: "ready" }]);
    post("<p>Not from the client</p>", null);
    post({ text: "<p>Not text</p>" });
    post("<p>Hi</p>");
    post("<p>Again</p>");
    expect(body()).toBe("");
    expect(told).toEqual([{ kind: "ready" }]);
  });

  it("shows the page, moving in its styles and attributes", () => {
    show(`<!doctype html>
      <html lang="fr" class="dark"><head>
        <title>Ignored</title>
        <style>p { color: red }</style>
      </head><body class="deck" style="margin: 0">
        <p style="color: blue">Hi</p>
      </body></html>`);
    expect(document.documentElement.lang).toBe("fr");
    expect(document.documentElement.className).toBe("dark");
    expect(document.head.innerHTML).toBe("<style>p { color: red }</style>");
    expect(document.body.className).toBe("deck");
    expect(document.body.getAttribute("style")).toBe("margin: 0");
    expect(find("p")?.getAttribute("style")).toBe("color: blue");
    expect(told).toEqual([{ kind: "ready" }, { kind: "scripts", count: 0 }]);
  });

  it("removes the page's own scripts and counts them, but no kit's", () => {
    vi.stubGlobal("ran", false);
    show(`
      <script>ran = true</script>
      <script src="/frame/frame.js"></script>
      <script src="data:text/javascript,ran=true"></script>
      <script type="module">ran = true</script>
      <script data-kit src="/frame/chart.js"></script>
      <noscript><script>ran = true</script></noscript>
      <script type="application/json" src="/a.json">{"bars": [1]}</script>
      <p onclick="ran = true" onmouseover="ran = true">Hi</p>`);
    expect(document.querySelectorAll("script")).toHaveLength(1);
    const data = find("script");
    expect(data?.getAttribute("type")).toBe("application/json");
    expect(data?.hasAttribute("src")).toBe(false);
    expect(data?.textContent).toBe('{"bars": [1]}');
    expect(find("p")?.getAttributeNames()).toEqual([]);
    expect(find("noscript")).not.toBeNull();
    expect(told.at(-1)).toEqual({ kind: "scripts", count: 5 });
    expect(globalThis.ran).toBe(false);
  });

  it("removes what could fetch, navigate or hold a document", () => {
    show(`
      <link rel="preconnect" href="https://example.com">
      <meta http-equiv="refresh" content="0; url=https://example.com">
      <base href="https://example.com/">
      <iframe srcdoc="<p>In</p>"></iframe>
      <object data="https://example.com/a"></object>
      <embed src="https://example.com/a">
      <template><img src="https://example.com/a"></template>
      <form action="https://example.com/"><input name="q"></form>
      <img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" attributionsrc>
      <p data-href="https://example.com/">Hi</p>
      <svg><a href="#x"><animate attributeName="href"
        to="https://example.com/" /><set attributeName="xlink:href"
        to="https://example.com/" /><set attributeName="onclick"
        to="ran = 1" />
        <animate attributeName="x" /></a></svg>`);
    const tags = [...document.body.querySelectorAll("*")].map(
      (element) => element.localName,
    );
    expect(tags).toEqual(["input", "img", "p", "svg", "a", "animate"]);
    expect(find("img")?.hasAttribute("attributionsrc")).toBe(false);
    expect(find("p")?.hasAttribute("data-href")).toBe(false);
    expect(find("animate")?.getAttribute("attributeName")).toBe("x");
  });

  it("moves a link's address off it, but an HTML link's into the page", () => {
    const XLINK = "http://www.w3.org/1999/xlink";
    show(`
      <a id="out" href="https://example.com/a" target="_blank" download
        ping="https://example.com/ping" tabindex="2">Out</a>
      <a id="in" href="#top" target="_blank">In</a>
      <map><area id="area" href="mailto:hi@example.com"></map>
      <svg><a id="svg" xlink:href="https://example.com/svg"><text>S</text></a>
        <a id="both" href="https://example.com/new"
          xlink:href="https://example.com/old"><text>B</text></a>
        <a id="svg-in" href="#p"><text>P</text></a>
        <a id="svg-xin" xlink:href="#p"><text>X</text></a></svg>`);
    const out = find("#out");
    expect(out?.getAttributeNames().sort()).toEqual([
      "data-href",
      "id",
      "role",
      "tabindex",
    ]);
    expect(out?.getAttribute("data-href")).toBe("https://example.com/a");
    expect(out?.getAttribute("role")).toBe("link");
    expect(out?.getAttribute("tabindex")).toBe("2");
    expect(find("#in")?.getAttribute("href")).toBe("#top");
    expect(find("#in")?.hasAttribute("target")).toBe(false);
    expect(find("#area")?.getAttribute("tabindex")).toBe("0");
    for (const [id, address] of [
      ["area", "mailto:hi@example.com"],
      ["svg", "https://example.com/svg"],
      ["both", "https://example.com/new"],
      ["svg-in", "#p"],
      ["svg-xin", "#p"],
    ]) {
      const link = find(`#${id}`);
      expect(link?.getAttribute("data-href")).toBe(address);
      expect(link?.hasAttribute("href")).toBe(false);
      expect(link?.hasAttributeNS(XLINK, "href")).toBe(false);
    }
  });

  it("tells the client of a link's click, Enter on a link, and Escape", () => {
    const replace = vi.spyOn(location, "replace").mockImplementation(() => {});
    show(`<p><a href="https://example.com/a"><b>Out</b></a>
      <a href="#top">In</a> <a>None</a></p>
      <svg><a href="#p"><text>P</text></a></svg>`);
    told = [];
    // The last listener sees whether the frame let the browser follow the
    // link, and keeps happy-dom from following it.
    let followed = false;
    window.addEventListener("click", (e) => {
      followed = !e.defaultPrevented;
      e.preventDefault();
    });
    const click = (element: Element | null) => {
      element?.dispatchEvent(
        new MouseEvent("click", { bubbles: true, cancelable: true }),
      );
      return followed;
    };
    const press = (element: Element | null, key: string) =>
      element?.dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
      );

    expect(click(find("b"))).toBe(false);
    // A place in the page replaces the frame's history entry.
    expect(click(find("[href='#top']"))).toBe(false);
    expect(replace).toHaveBeenCalledExactlyOnceWith("#top");
    // So does an SVG link's, though its address moved off it.
    expect(click(find("text"))).toBe(false);
    expect(replace).toHaveBeenLastCalledWith("#p");
    expect(click(find("a:not([href], [data-href])"))).toBe(false);
    expect(press(find("[data-href]"), "Enter")).toBe(false);
    expect(press(find("p"), "Enter")).toBe(true);
    press(find("p"), "Escape");
    const link = { kind: "link", url: "https://example.com/a" };
    expect(told).toEqual([link, link, { kind: "escape" }]);
  });

  it("calls the kit's scripts once the page is in, through a failure", () => {
    const drawn: string[] = [];
    const draw = vi.fn((root: Element) => drawn.push(root.innerHTML));
    const start = vi.fn(() => {
      throw new Error("Bad deck");
    });
    vi.stubGlobal("HouseChart", { draw });
    vi.stubGlobal("HouseDeck", { start });
    const chart = `<figure class="chart" data-chart="bar"></figure>`;
    show(chart);
    expect(draw).toHaveBeenCalledWith(document.body);
    expect(start).toHaveBeenCalledWith(document.body);
    expect(drawn).toEqual([chart]);
    expect(told.at(-1)).toEqual({ kind: "scripts", count: 0 });
  });

  // Spread into one call, a form's 100,000 children overflow the stack.
  it("keeps the 100,000 children of a form", () => {
    show(`<div><form>${"<!---->".repeat(100_000)}<input></form></div>`);
    expect(find("form")).toBeNull();
    expect(find("div")?.childNodes).toHaveLength(100_001);
    expect(find("div")?.lastChild).toBe(find("input"));
  }, 60_000);

  // happy-dom lets no named element stand in for a document's or a form's
  // own names, so a script that read them off the page would pass this test
  // too. Thus the test shows only that such a page goes through the frame,
  // and the escape runs' `kit-clobber.html` holds the frame against these
  // names in browsers.
  it("holds against a page that names the frame's own names", () => {
    show(`
      <img name="body"><img name="head"><img name="documentElement">
      <form name="querySelectorAll"></form><img name="postMessage">
      <div id="HouseChart"></div><div id="HouseDeck"></div>
      <img name="parent"><div id="client"></div>
      <a id="parentNode" href="https://example.com/a">Out</a>
      <script>ran = true</script>`);
    expect(find("#parentNode")?.getAttribute("data-href")).toBe(
      "https://example.com/a",
    );
    expect(find("script")).toBeNull();
    expect(told.at(-1)).toEqual({ kind: "scripts", count: 1 });
  });
});

// The kit fixes its globals for good, so these come after the tests that
// stand in for it. The deck adds its listeners through EventTarget's own
// method, which the window here, Node's global, refuses, so only the escape
// tests in browsers run the deck.
describe("the frame with the documents kit's charts", () => {
  beforeAll(() => {
    // The frame loads the kit's scripts before its own, into an empty page.
    document.body.replaceChildren();
    new Function(chartScript)();
    expect(body()).toBe("");
  });

  const bars = `<figure class="chart" data-chart="bar">
    <script type="application/json">{"title": "Sales", "labels": ["Q1", "Q2"],
      "series": [{"name": "2026", "values": [1, 2]}]}</script></figure>`;

  it("draws a page's charts with its own copy of the kit", () => {
    vi.stubGlobal("ran", false);
    show(`<html data-kit="1"><body>${bars}
      <script data-kit>ran = true</script>
      <script src="chart.js" data-kit></script>`);
    expect(find("figcaption")?.textContent).toBe("Sales");
    expect(document.querySelectorAll("figure rect[fill]")).toHaveLength(2);
    expect(find("figure > script")?.textContent).toContain('"Sales"');
    expect(told.at(-1)).toEqual({ kind: "scripts", count: 0 });
    expect(globalThis.ran).toBe(false);
  });

  it("draws through a page that names what the kit reads", () => {
    show(`
      <img name="querySelectorAll"><img name="querySelector">
      <form name="classList"></form><img name="history"><img name="location">
      <div id="HouseChart"></div><div id="getComputedStyle"></div>
      <div id="matchMedia"></div><div id="ResizeObserver"></div>
      <div id="requestAnimationFrame"></div>${bars}`);
    expect(find("figcaption")?.textContent).toBe("Sales");
    expect(told.at(-1)).toEqual({ kind: "scripts", count: 0 });
  });
});

declare global {
  var ran: boolean;
}
