// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/app";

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
    expect(words(bots[0].querySelector(".routine"))).toMatch(
      /^Shopper last ran /,
    );
    expect(bots[0].querySelector("a")?.getAttribute("href")).toMatch(
      /^\/bot\/[0-9a-f]+$/,
    );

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
