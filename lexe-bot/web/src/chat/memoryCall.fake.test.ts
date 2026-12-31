// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";
import { BOX, fillBox } from "../test/box";
import { sizeMessageList } from "../test/list";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

sizeMessageList();

describe("a memory tool's call, on the fake", () => {
  it("says what the agent remembered, and links to it in Settings", {
    timeout: 30_000,
  }, async () => {
    vi.resetModules();
    const { views, target, shows, flushSync } = await startApp("signed_in");
    await until(() => expect(views.homes.length).toBeGreaterThan(0));
    const cloud = views.homes.find((h) => h.name === "Cloud")!.id;

    // The fake's agent keeps a message with "remember" in it.
    const box = target.querySelector<HTMLElement>(BOX)!;
    fillBox(box, "Please remember I like tea");
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await shows("Remembered: Please remember I like tea");

    const link = [...target.querySelectorAll("a")].find(
      (a) => a.textContent?.trim() === "What your agent remembers",
    )!;
    link.click();
    await until(() => {
      flushSync();
      expect(location.pathname + location.search).toBe(
        `/settings?detail=memory&action=memory-${cloud}`,
      );
      expect(document.activeElement?.id).toBe(`memory-${cloud}`);
    });
    const notes = document.activeElement!.querySelectorAll("li p.text");
    expect([...notes].map((note) => note.textContent)).toContain(
      "Please remember I like tea",
    );
  });
});
