// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/app";
import { startFake } from "../test/fake";

// The fake, which the app's test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });

let unmountPage = () => {};
afterEach(() => {
  unmountPage();
  document.body.replaceChildren();
});

/** Shopper's page, on the fake's bots. */
async function shopper() {
  vi.resetModules();
  const fake = await startFake("bots");
  const { views } = fake;
  await until(() => expect(views.routines.length).toBeGreaterThan(0));
  const chat = views.chats.find((c) => c.title === "Shopper")!;

  // The page, after the fake, so that both use the same Svelte.
  const { flushSync, mount, unmount } = await import("svelte");
  const Page = (await import("./BotPage.svelte")).default;
  const target = document.body.appendChild(document.createElement("div"));
  const page = mount(Page, { target, props: { chat: chat.id } });
  unmountPage = () => unmount(page);
  flushSync();

  const text = () => {
    flushSync();
    return target.textContent?.replace(/\s+/g, " ") ?? "";
  };
  const control = (name: string) =>
    [...target.querySelectorAll<HTMLElement>("button, a")].find(
      (e) => e.textContent?.trim() === name,
    );
  const bot = () => views.chats.find((c) => c.id === chat.id)?.bot;
  return { ...fake, chat, target, text, control, bot, flushSync };
}

describe("a bot's page, on the fake", () => {
  it("shows the bot and its routines alone", {
    timeout: 30_000,
  }, async () => {
    const { chat, target, text, control } = await shopper();
    expect(target.querySelector("h1")?.textContent).toBe("Shopper");
    expect(text()).toMatch(/A bot since \w+ \d+(, \d{4})?, on Cloud/);
    expect(control("Back to the chat")?.getAttribute("href")).toBe(
      `/chat/${chat.id}`,
    );

    // Its own routine, and not Morning brief's or one in no bot.
    const list = target.querySelector("ul[aria-label='Routines']");
    const titles = [...(list?.querySelectorAll(".title") ?? [])].map(
      (e) => e.textContent,
    );
    expect(titles).toEqual(["Shopper"]);
    // In a bot, a routine's line names no home or chat.
    expect(list?.querySelector(".when")?.textContent).not.toContain(" · on ");
  });

  it("says a deleted bot isn't here, and shows nothing of it", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, chat, target, text } = await shopper();
    dispatch({ kind: "delete", chat: chat.id });
    await until(() =>
      expect(text()).toContain("This bot isn't here. It may be deleted."),
    );
    expect(views.chats.some((c) => c.id === chat.id)).toBe(false);
    expect(target.querySelector(".back, .hero, ul")).toBeNull();
  });

  it("changes the ghost and the pin", { timeout: 30_000 }, async () => {
    const { target, text, control, bot, flushSync } = await shopper();
    expect(bot()).toMatchObject({ color: "lime", shape: "round" });

    const pick = (name: string) => {
      target.querySelector<HTMLInputElement>(`[aria-label='${name}']`)?.click();
      flushSync();
    };
    pick("Sky");
    await until(() => expect(bot()).toMatchObject({ color: "sky" }));
    pick("Tall");
    await until(() => expect(bot()).toMatchObject({ shape: "tall" }));
    expect(
      target.querySelector<HTMLInputElement>("[aria-label='Sky']")?.checked,
    ).toBe(true);

    // Pinned in the fake, so the page offers to unpin it.
    control("Unpin")?.click();
    await until(() => expect(bot()?.pin).toBeNull());
    expect(text()).toContain("Pin to top");
  });

  it("closes a routine's form as another bot's page opens", {
    timeout: 30_000,
  }, async () => {
    vi.resetModules();
    const bots = await startFake("bots");
    await until(() => expect(bots.views.routines.length).toBeGreaterThan(0));
    const [shopper, brief] = ["Shopper", "Morning brief"].map(
      (title) => bots.views.chats.find((c) => c.title === title)!.id,
    );
    unmountPage();
    vi.resetModules();
    const app = await startApp("bots", `/bot/${shopper}`);
    await app.shows("Check the price of a return flight");
    const routines = JSON.stringify(app.views.routines);

    app.target
      .querySelector<HTMLElement>("[aria-label='Edit routine']")!
      .click();
    app.flushSync();
    expect(app.text()).toContain("Edit routine");
    history.pushState(null, "", `/bot/${brief}`);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await app.shows("Tell me what's on my calendar today.");
    expect(app.text()).not.toContain("Edit routine");
    expect(app.target.querySelector("form button[type='submit']")).toBeNull();
    expect(JSON.stringify(app.views.routines)).toBe(routines);
  });

  it("adds a routine that posts in the bot", {
    timeout: 30_000,
  }, async () => {
    const { views, chat, target, text, control, flushSync } = await shopper();
    control("Add a routine")?.click();
    flushSync();
    // The bot's home and chat are the routine's, so the form asks neither.
    const labels = [...target.querySelectorAll("form .field > label")];
    expect(labels.map((label) => label.textContent?.trim())).toEqual([
      "Message to the agent",
      "Name (optional)",
      "When",
      "Time",
    ]);
    expect(text()).not.toContain("Posting to");
    expect(text()).toContain("It runs on Cloud, and posts in Shopper.");

    const prompt = target.querySelector("textarea")!;
    prompt.value = "Check the price of a train to Porto";
    prompt.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    target.querySelector("form")!.requestSubmit();
    await until(() =>
      expect(
        views.routines.find((r) => r.prompt.includes("Porto")),
      ).toMatchObject({
        posts: { kind: "chat", id: chat.id },
        home: chat.home,
      }),
    );
  });
});
