// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

describe("the Bots page, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("takes the Routines page's address", { timeout: 30_000 }, async () => {
    const app = await startApp("bots", "/routines");
    await app.shows("All bots");
    expect(location.pathname).toBe("/bots");
  });

  it("isn't there with the switch off, nor is a bot's", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("signed_in", "/bots");
    await app.shows("Nothing here");
    expect(app.views.bots).toBeNull();
    // Nothing in the sidebar is the page that shows.
    expect(app.target.querySelectorAll("[aria-current]")).toHaveLength(0);
    expect(app.text()).not.toContain("New bot");

    history.pushState(null, "", "/bot/x");
    window.dispatchEvent(new PopStateEvent("popstate"));
    app.flushSync();
    expect(app.text()).toContain("Nothing here");
    expect(app.target.querySelectorAll("[aria-current]")).toHaveLength(0);

    // Nor does a chat's menu offer to make it one.
    const chat = app.views.chats[0];
    history.pushState(null, "", `/chat/${chat.id}`);
    window.dispatchEvent(new PopStateEvent("popstate"));
    const actions = () =>
      app.target.querySelector<HTMLElement>("[aria-label='Chat actions']");
    await until(() => expect(actions()).not.toBeNull());
    actions()!.click();
    app.flushSync();
    expect(app.text()).toContain("New chat on this home");
    expect(app.text()).not.toContain("Make this a bot");
    expect(app.target.querySelector(".chat-head .bot")).toBeNull();
  });

  it("lists each bot's routines, and the routines in no bot", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("bots", "/bots");
    await app.shows("Not in a bot yet");
    const words = (e: Element | null | undefined) =>
      e?.textContent?.replace(/\s+/g, " ").trim();

    const bots = app.target.querySelectorAll("ul[aria-label='Your bots'] li");
    expect([...bots].map((li) => words(li.querySelector(".name")))).toEqual([
      "Shopper",
      "Morning brief",
    ]);
    const routines = [...bots].map((li) =>
      [...li.querySelectorAll(".routine")].map(words),
    );
    expect(routines).toEqual([
      [expect.stringMatching(/^Shopper Last ran /)],
      [expect.stringMatching(/^Morning brief Waiting for you since /)],
    ]);
    // Each bot's row leads to its page, and a routine that waits to the chat
    // it waits in.
    const [shopper, brief] = ["Shopper", "Morning brief"].map(
      (title) => app.views.chats.find((c) => c.title === title)!.id,
    );
    const links = [...bots].map((li) =>
      [...li.querySelectorAll("a")].map((a) => a.getAttribute("href")),
    );
    expect(links).toEqual([
      [`/bot/${shopper}`],
      [`/bot/${brief}`, `/chat/${brief}`],
    ]);

    const loose = app.target.querySelector(
      "ul[aria-label='Routines in no bot']",
    );
    const titles = [...(loose?.querySelectorAll(".title") ?? [])].map(words);
    expect(titles.sort()).toEqual(["Plants", "Weekly review"]);
    // Routines in no bot are edited here, but new ones go in a bot.
    expect(loose?.querySelector("[aria-label='Edit routine']")).not.toBeNull();
    expect(app.text()).not.toContain("New routine");
  });
});
