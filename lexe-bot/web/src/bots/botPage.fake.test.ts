// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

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
    expect(text()).toMatch(/A bot since \w+ \d+, on Cloud/);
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

  it("adds a routine that posts in the bot", {
    timeout: 30_000,
  }, async () => {
    const { views, chat, target, text, control, flushSync } = await shopper();
    control("Add a routine")?.click();
    flushSync();
    // The bot's home and chat are the routine's, so the form asks neither.
    expect(target.querySelector("select[id$='-home']")).toBeNull();
    expect(target.querySelector("select[id$='-chat']")).toBeNull();
    expect(text()).toContain("It runs on Cloud, and posts in Shopper.");

    const prompt = target.querySelector("textarea")!;
    prompt.value = "Check the price of a train to Porto";
    prompt.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    target.querySelector("form")!.requestSubmit();
    await until(() =>
      expect(
        views.routines.find((r) => r.prompt.includes("Porto")),
      ).toMatchObject({ chat: chat.id, home: chat.home }),
    );
  });
});
