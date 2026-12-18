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

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

describe("a row the user opened or closed, on the fake", () => {
  it("stays so as the next turn arrives", { timeout: 30_000 }, async () => {
    vi.resetModules();
    const { views, target, shows, flushSync } = await startApp("signed_in");
    await shows("Tidy Downloads");
    [...target.querySelectorAll("a")]
      .find((a) => words(a)?.includes("Tidy Downloads"))
      ?.click();

    // The turn's steps, and in them its reasoning and its listing, which
    // start closed.
    const toggle = (name: string) =>
      [...target.querySelectorAll<HTMLElement>(".toggle")].find((t) =>
        words(t)?.startsWith(name),
      );
    const opened = () =>
      ["2 steps", "Reasoning", "Ran ls ~/Downloads"].map((name) =>
        toggle(name)?.getAttribute("aria-expanded"),
      );
    await until(() => {
      flushSync();
      expect(opened()).toEqual(["false", undefined, undefined]);
    });
    toggle("2 steps")?.click();
    flushSync();
    expect(opened()).toEqual(["true", "false", "false"]);
    toggle("Reasoning")?.click();
    toggle("Ran ls ~/Downloads")?.click();
    flushSync();
    expect(opened()).toEqual(["true", "true", "true"]);

    const box =
      target.querySelector<HTMLTextAreaElement>(".composer textarea")!;
    box.value = "Give me a quick fact";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await shows("Sure! Here is a quick answer");
    await until(() => expect(views.chat?.run).toBe("idle"));
    flushSync();
    expect(opened()).toEqual(["true", "true", "true"]);
  });
});
