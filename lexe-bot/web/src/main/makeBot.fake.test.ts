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

/** Opens `path`, as a link or Back does. */
function go(path: string) {
  history.pushState(null, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

/** Starts a new bot named `name`, drawn with points, from the sidebar. */
async function startBot(
  app: Awaited<ReturnType<typeof startApp>>,
  name = "Plants",
) {
  app.click("New bot");
  const dialog = document.querySelector("dialog")!;
  expect(dialog.querySelector("h2")?.textContent).toBe("New bot");
  const field = dialog.querySelector<HTMLInputElement>("input:not([type])")!;
  field.value = name;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  dialog.querySelector<HTMLInputElement>("[aria-label='Points']")!.click();
  app.flushSync();
  inDialog("Start");
  await until(() => {
    app.flushSync();
    expect(header(app)).toBe(`New bot: ${name}`);
  });
}

/** The bot the chat's header names, if it names one. */
function header(app: Awaited<ReturnType<typeof startApp>>) {
  return app.target.querySelector(".chat-head .bot .name")?.textContent;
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
    // The ghost no other bot has, in color or shape, as a picker suggests
    // it.
    const free = views.bots!.free_ghost;
    const others = views.chats.flatMap((c) => (c.bot ? [c.bot] : []));
    expect(others).toHaveLength(2);
    expect(others.map((b) => b.color)).not.toContain(free.color);
    expect(others.map((b) => b.shape)).not.toContain(free.shape);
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

  it("becomes a chat again, its routines deleted", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("bots", "/");
    const { views } = app;
    await app.shows("Shopper");
    const shopper = views.chats.find((c) => c.title === "Shopper")!;
    history.replaceState(null, "", `/bot/${shopper.id}`);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await app.shows("Keeps the conversation and deletes its routine.");

    app.click("Make it a chat again");
    const dialog = document.querySelector("dialog")!;
    expect(dialog.textContent).toContain("Make “Shopper” a chat again?");
    expect(dialog.querySelector("p")?.textContent).toBe(
      "Keeps the conversation. Its routine is deleted too.",
    );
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

    // The new chat is the bot's, before its first message.
    await startBot(app);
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
    // It renames as a bot.
    const rename = target.querySelector<HTMLElement>(".rename-chat")!;
    expect(rename.getAttribute("aria-label")).toBe("Rename bot");
    rename.click();
    app.flushSync();
    const field = target.querySelector(".chat-head input.rename");
    expect(field?.getAttribute("aria-label")).toBe("Bot's name");

    // The message started it, so the next new chat is a chat.
    go("/");
    await app.shows("What should we do?");
    expect(header(app)).toBeUndefined();
  });

  it("waits while the person goes elsewhere, for a suggestion to start it", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("bots", "/");
    const { views } = app;
    await app.shows("Shopper");
    await startBot(app);

    go("/settings");
    await app.shows("Settings");
    go("/");
    await until(() => {
      app.flushSync();
      expect(header(app)).toBe("New bot: Plants");
    });
    app.click("Help me log my mood every night");
    await until(() => {
      const chat = views.chats.find((c) => c.title === "Plants");
      expect(chat?.bot).toMatchObject({ shape: "points" });
    });
  });

  it("stays through a lock, for the message that starts it", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("bots", "/");
    const { views, target } = app;
    await app.shows("Shopper");
    await startBot(app);
    const box = () =>
      target.querySelector<HTMLTextAreaElement>(".composer textarea")!;
    box().value = "Water the plants each morning";
    box().dispatchEvent(new Event("input", { bubbles: true }));

    target.querySelector<HTMLElement>("button[aria-label='Account']")!.click();
    app.flushSync();
    app.click("Lock");
    await app.shows("Unlock lexe.bot");
    app.fill("input[autocomplete=current-password]", "a password");
    app.submit();
    await until(() => expect(views.session?.kind).toBe("ready"));
    go("/");
    await until(() => {
      app.flushSync();
      expect(header(app)).toBe("New bot: Plants");
      expect(box().value).toBe("Water the plants each morning");
    });
    box().dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await until(() => {
      const chat = views.chats.find((c) => c.title === "Plants");
      expect(chat?.bot).toMatchObject({ shape: "points" });
    });
  });

  it("goes with New chat, or with its Cancel", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("bots", "/");
    const { views, target } = app;
    await app.shows("Shopper");
    const chats = views.chats.length;

    await startBot(app);
    target.querySelector<HTMLElement>(".new a[href='/']")!.click();
    app.flushSync();
    expect(header(app)).toBeUndefined();
    expect(target.querySelector(".chat-head h1")?.textContent?.trim()).toBe(
      "New chat",
    );

    await startBot(app, "Shopper 2");
    const cancel = target.querySelector<HTMLElement>(
      ".chat-head button[aria-label='Cancel the new bot']",
    );
    expect(cancel?.textContent?.trim()).toBe("Cancel");
    cancel?.click();
    app.flushSync();
    expect(header(app)).toBeUndefined();
    await until(() =>
      expect(document.activeElement?.textContent).toBe("What should we do?"),
    );
    // Neither sent anything.
    expect(views.chats).toHaveLength(chats);
  });
});
