// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

/** Clicks the button named `name` in the dialog that shows. */
function inDialog(name: string) {
  const buttons = document.querySelectorAll<HTMLElement>("dialog button");
  const button = [...buttons].find((b) => b.textContent?.trim() === name);
  if (!button) throw new Error(`No button named ${name} in a dialog`);
  button.click();
}

describe("a chat made a bot, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("takes the name and ghost picked", { timeout: 30_000 }, async () => {
    const app = await startApp("bots", "/");
    const { dispatch, views, target } = app;
    await app.shows("Shopper");
    const chat = views.chats.find((c) => !c.bot)!;

    // Its home is a computer, which takes a paired device's requests alone.
    const home = () => views.homes.find((h) => h.id === chat.home)!;
    dispatch({ kind: "pair", home: chat.home, code: "1234 5678" });
    await until(() => expect(home().state.kind).toBe("online"));

    // From its menu in the sidebar.
    const row = target.querySelector(`a[data-chat='${chat.id}']`)!;
    row.parentElement!.querySelector<HTMLElement>(".trigger")!.click();
    app.flushSync();
    app.click("Make this a bot");
    const dialog = document.querySelector("dialog")!;
    expect(dialog.querySelector("h2")?.textContent).toBe("Make this a bot");
    const name = dialog.querySelector<HTMLInputElement>("input:not([type])")!;
    expect(name.value).toBe(chat.title);
    // The ghost no other bot has, as a picker suggests it.
    const free = views.bots!.free_ghost;
    const checked = [...dialog.querySelectorAll("input:checked")].map((e) =>
      e.getAttribute("aria-label")?.toLowerCase(),
    );
    expect(checked).toEqual([free.color, free.shape]);

    name.value = "Groceries";
    name.dispatchEvent(new Event("input", { bubbles: true }));
    dialog.querySelector<HTMLInputElement>("[aria-label='Points']")!.click();
    app.flushSync();
    inDialog("Make it a bot");
    const bot = () => views.chats.find((c) => c.id === chat.id);
    await until(() =>
      expect(bot()).toMatchObject({
        title: "Groceries",
        bot: { color: free.color, shape: "points" },
      }),
    );
    // It moves to the bots' rows.
    await until(() =>
      expect(
        target.querySelector(
          `ul[aria-labelledby='bots-label'] a[data-chat='${chat.id}']`,
        ),
      ).not.toBeNull(),
    );
  });

  it("becomes a chat again, its routines stopped", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("bots", "/");
    const { views } = app;
    await app.shows("Shopper");
    const shopper = views.chats.find((c) => c.title === "Shopper")!;
    history.replaceState(null, "", `/bot/${shopper.id}`);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await app.shows("Keeps the conversation; its routine stops.");

    app.click("Make it a chat again");
    const dialog = document.querySelector("dialog")!;
    expect(dialog.textContent).toContain("Make “Shopper” a chat again?");
    inDialog("Make it a chat");
    await until(() => {
      expect(location.pathname).toBe(`/chat/${shopper.id}`);
      expect(views.chats.find((c) => c.id === shopper.id)?.bot).toBeNull();
      expect(views.routines.some((r) => r.chat === shopper.id)).toBe(false);
    });
  });
});

describe("a new bot, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("starts with the new chat's first message", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("bots", "/");
    const { views, target } = app;
    await app.shows("Shopper");

    app.click("New bot");
    const dialog = document.querySelector("dialog")!;
    expect(dialog.querySelector("h2")?.textContent).toBe("New bot");
    const name = dialog.querySelector<HTMLInputElement>("input:not([type])")!;
    name.value = "Plants";
    name.dispatchEvent(new Event("input", { bubbles: true }));
    dialog.querySelector<HTMLInputElement>("[aria-label='Points']")!.click();
    app.flushSync();
    inDialog("Start");

    // The new chat is the bot's, before its first message.
    await until(() => {
      app.flushSync();
      expect(target.querySelector(".chat-head .bot .name")?.textContent).toBe(
        "Plants",
      );
    });
    const box =
      target.querySelector<HTMLTextAreaElement>(".composer textarea")!;
    expect(box.placeholder).toBe("Ask Plants to do something");

    box.value = "Water the plants each morning";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await until(() => {
      const chat = views.chats.find((c) => c.title === "Plants");
      expect(chat?.bot).toMatchObject({ shape: "points" });
      expect(location.pathname).toBe(`/chat/${chat?.id}`);
    });
    // Its header links to its page.
    await until(() => {
      app.flushSync();
      const link = target.querySelector(".chat-head a.bot");
      expect(link?.getAttribute("href")).toMatch(/^\/bot\/[0-9a-f]+$/);
    });
    expect(
      target.querySelector<HTMLTextAreaElement>(".composer textarea")
        ?.placeholder,
    ).toBe("Reply to Plants");
  });
});
