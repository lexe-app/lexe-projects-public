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
    const { views, target } = app;
    await app.shows("Shopper");
    const chat = views.chats.find((c) => !c.bot)!;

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
