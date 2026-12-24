// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PrivacyLevelView } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

type App = Awaited<ReturnType<typeof startApp>>;

/** The row of the chat `title`, in `list`. */
function row(app: App, list: "bots" | "chats", title: string) {
  const rows = app.target.querySelectorAll<HTMLElement>(
    `ul[aria-labelledby='${list}-label'] a[data-chat]`,
  );
  const found = [...rows].find((row) => row.textContent?.includes(title));
  if (!found) throw new Error(`No row of ${title} in the ${list}`);
  return found;
}

const icon = (row: HTMLElement) => row.querySelector(".computer");
const words = (row: HTMLElement) =>
  row.textContent?.replace(/\s+/g, " ").trim();
/** The drawing of each icon in `e`. */
const drawings = (e: Element | null | undefined) =>
  [...(e?.querySelectorAll("svg") ?? [])].map((svg) => svg.innerHTML);

describe("where a chat lives, in the list, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("shows on the chats of the user's own computers alone", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("signed_in");
    await app.shows("Weekly report");

    const report = row(app, "chats", "Weekly report");
    expect(words(report)).toBe("Weekly report (Work laptop)");
    expect(icon(report)?.getAttribute("title")).toBe("Work laptop");
    // The icon that the homes' list has for it.
    const homes = [...app.target.querySelectorAll(".home-row")];
    const laptop = homes.find((e) => e.textContent?.includes("Work laptop"));
    expect(drawings(icon(report))).toHaveLength(1);
    expect(drawings(icon(report))).toEqual(drawings(laptop));

    for (const title of ["Tidy Downloads", "Three days in Lisbon"]) {
      expect(words(row(app, "chats", title))).toBe(title);
      expect(icon(row(app, "chats", title))).toBeNull();
    }
  });

  it("shows on a bot's row likewise", { timeout: 30_000 }, async () => {
    const app = await startApp("bots");
    const { views } = app;
    await app.shows("Shopper");
    expect(icon(row(app, "bots", "Shopper"))).toBeNull();

    // The same bot, on the laptop.
    const laptop = views.homes.find((home) => home.kind === "machine")!;
    views.chats = views.chats.map((chat) =>
      chat.title === "Shopper" ? { ...chat, home: laptop.id } : chat,
    );
    app.flushSync();
    const shopper = row(app, "bots", "Shopper");
    expect(words(shopper)).toBe("Shopper (Work laptop) (pinned)");
    expect(icon(shopper)?.getAttribute("title")).toBe("Work laptop");
  });

  it("doesn't show once the computer is removed", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("signed_in");
    const { dispatch, views } = app;
    await app.shows("Weekly report");
    const laptop = views.homes.find((home) => home.kind === "machine")!;
    dispatch({ kind: "delete_home", home: laptop.id, name: laptop.name });
    await until(() => expect(views.homes).toHaveLength(1));
    app.flushSync();
    expect(words(row(app, "chats", "Weekly report"))).toBe("Weekly report");
  });

  it("shows no lock in the list, whatever a chat's level", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("bots");
    const { views } = app;
    await app.shows("Shopper");

    // The open chat's header has one.
    row(app, "chats", "Weekly report").click();
    await until(() => expect(views.chat?.title).toBe("Weekly report"));
    app.flushSync();
    const [lock] = drawings(app.target.querySelector(".chat-head .level"));
    expect(lock).toBeTruthy();

    const levels: (PrivacyLevelView | null)[] = [
      "tee",
      "zdr",
      "unchecked",
      null,
    ];
    for (const level of levels) {
      views.chats = views.chats.map((chat) => ({ ...chat, level }));
      app.flushSync();
      const rows = [...app.target.querySelectorAll("a[data-chat]")];
      expect(rows).toHaveLength(views.chats.length);
      for (const row of rows) {
        expect(drawings(row)).not.toContain(lock);
        expect(row.querySelector(".level")).toBeNull();
        expect(row.textContent).not.toContain("who can read it");
      }
    }
  });
});
