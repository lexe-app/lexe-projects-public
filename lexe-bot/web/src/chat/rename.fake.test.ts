// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";
import { sizeMessageList } from "../test/list";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

sizeMessageList();

const TITLE = "Tidy Downloads";
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

describe("renaming a chat, on the fake", () => {
  it("takes the button beside its title", { timeout: 30_000 }, async () => {
    const app = await startApp("signed_in");
    await app.shows(TITLE);
    [...app.target.querySelectorAll("a")]
      .find((a) => words(a) === TITLE)
      ?.click();
    const button = 'button[aria-label="Rename chat"]';
    await until(() => expect(app.target.querySelector(button)).not.toBeNull());
    const title = () => words(app.target.querySelector(".chat-head h1"));
    expect(title()).toBe(TITLE);

    app.target.querySelector<HTMLElement>(button)?.click();
    app.flushSync();
    const field = app.target.querySelector<HTMLInputElement>(
      'input[aria-label="Chat\'s name"]',
    );
    expect(field?.value).toBe(TITLE);
    // The field takes the button's place until it's done.
    expect(app.target.querySelector(button)).toBeNull();

    if (!field) throw new Error("No field");
    field.value = "Downloads, tidied";
    field.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await until(() => expect(title()).toBe("Downloads, tidied"));
    expect(app.target.querySelector(button)).not.toBeNull();
  });
});
