// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** The app, signed in, with the sidebar's search box and what it shows. */
async function start() {
  vi.resetModules();
  const app = await startApp("signed_in");
  await app.shows("Three days in Lisbon");
  const { target, flushSync } = app;
  const box = target.querySelector<HTMLInputElement>(
    ".sidebar input[type=search]",
  )!;
  const type = (query: string) => {
    box.value = query;
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const key = (on: Element, key: string) => {
    on.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    flushSync();
  };
  const titles = (selector: string) =>
    [...target.querySelectorAll(`.sidebar ${selector} .title`)].map(words);
  /** Each chat found's title, and its excerpt with the matches in []. */
  const hits = () =>
    [...target.querySelectorAll(".sidebar .hit")].map((hit) => {
      const excerpt = hit.querySelector(".excerpt");
      if (!excerpt) return [words(hit.querySelector(".title"))];
      const marked = excerpt.cloneNode(true) as Element;
      for (const mark of marked.querySelectorAll("mark")) {
        mark.replaceWith(`[${mark.textContent}]`);
      }
      return [words(hit.querySelector(".title")), words(marked)];
    });
  /** Waits for the search for `query` to finish. */
  const found = (query: string) =>
    until(() => {
      flushSync();
      expect(app.views.search).toMatchObject({ kind: "hits", query });
    });
  return { ...app, box, type, key, titles, hits, found };
}

describe("the search of the chats, on the fake", () => {
  it("finds them by title and text, each excerpt's matches marked", {
    timeout: 30_000,
  }, async () => {
    const { box, type, titles, hits, found, target } = await start();
    // No more than the core searches.
    expect(box.maxLength).toBe(256);
    expect(titles(".chats")).toEqual([
      "Weekly report",
      "Tidy Downloads",
      "Three days in Lisbon",
    ]);

    // In the list's place, the chats found.
    type("LISBON");
    await found("LISBON");
    expect(target.querySelector(".sidebar .chats")).toBeNull();
    expect(hits()).toEqual([["Three days in Lisbon"]]);

    // Every word, without its accents, in one of the agent's answers.
    type("pasteis belem");
    await found("pasteis belem");
    expect(hits()).toEqual([
      [
        "Three days in Lisbon",
        "…de fados*. ### Day 2: [Belém] 1. [Pastéis] de [Belém], early, " +
          "while they're warm. 2. The Jerónimos Monastery. 3. Walk along…",
      ],
    ]);
    // Plain text, which no markdown renders.
    const excerpt = target.querySelector(".sidebar .excerpt")!;
    expect(excerpt.querySelector("strong, em, a, h3")).toBeNull();

    // None, in a line.
    type("pasteis tokyo");
    await found("pasteis tokyo");
    expect(hits()).toEqual([]);
    expect(words(target.querySelector(".sidebar .none"))).toBe(
      "No chats match.",
    );
  });

  it("clears with Escape, which brings the list back", {
    timeout: 30_000,
  }, async () => {
    const { box, type, key, titles, hits, found, views, flushSync } =
      await start();
    type("weekly");
    await found("weekly");
    expect(hits()).toEqual([["Weekly report"]]);

    key(box, "Escape");
    expect(box.value).toBe("");
    await until(() => {
      flushSync();
      expect(views.search).toEqual({ kind: "off" });
    });
    expect(hits()).toEqual([]);
    expect(titles(".chats")).toHaveLength(3);

    // From a chat found, too, and focus goes back to the box.
    type("weekly");
    await found("weekly");
    key(box, "ArrowDown");
    const hit = document.activeElement!;
    expect(words(hit.querySelector(".title"))).toBe("Weekly report");
    key(hit, "Escape");
    expect(box.value).toBe("");
    expect(document.activeElement).toBe(box);
  });

  it("opens a chat found, by a click or by Enter", {
    timeout: 30_000,
  }, async () => {
    const { box, type, key, found, views, target, flushSync } = await start();
    type("sardines");
    await found("sardines");
    target.querySelector<HTMLElement>(".sidebar .hit a")!.click();
    await until(() => {
      flushSync();
      expect(views.chat?.title).toBe("Three days in Lisbon");
    });
    expect(location.pathname).toBe(`/chat/${views.chat?.id}`);
    expect(box.value).toBe("sardines");

    type("tidy");
    await found("tidy");
    key(box, "Enter");
    await until(() => {
      flushSync();
      expect(views.chat?.title).toBe("Tidy Downloads");
    });
  });
});
