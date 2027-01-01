// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

describe("a reply the user hasn't seen, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("marks its chat until it opens", { timeout: 30_000 }, async () => {
    const app = await startApp("signed_in");
    const { views, dispatch } = app;
    await app.shows("Tidy Downloads");
    /** The chats whose row shows the new reply's dot. */
    const marked = () => {
      app.flushSync();
      const rows = app.target.querySelectorAll<HTMLElement>("a[data-chat]");
      return [...rows]
        .filter((row) => row.querySelector(".marker.new"))
        .map((row) => row.dataset.chat);
    };
    expect(marked()).toEqual([]);

    // Seeing a chat writes the account's first read, after which a reply
    // can be unread.
    const rows = app.target.querySelectorAll<HTMLElement>("a[data-chat]");
    const tidy = [...rows].find((row) =>
      row.textContent?.includes("Tidy Downloads"),
    );
    tidy?.click();
    await until(() => expect(views.chat?.title).toBe("Tidy Downloads"));
    app.flushSync();

    // A routine runs on the cloud home while that chat shows.
    const cloud = views.homes.find((home) => home.kind === "cloud")!;
    dispatch({
      kind: "save_routine",
      id: null,
      home: cloud.id,
      schedule: { kind: "cron", expr: "0 9 * * *", tz: "UTC" },
      // A quick reply, which ends the turn without a call.
      prompt: "Say hello, quick",
      name: null,
      posts: { kind: "fresh" },
      enabled: true,
      auto: false,
    });
    await until(() => expect(views.routines).toHaveLength(1));
    dispatch({ kind: "run_routine", id: views.routines[0].id });
    await until(() => expect(marked()).toHaveLength(1));
    const [chat] = marked();
    const row = app.target.querySelector<HTMLElement>(`a[data-chat="${chat}"]`);
    const dot = row?.querySelector(".marker.new");
    expect(dot?.getAttribute("title")).toBe("New reply");
    expect(dot?.textContent).toContain("(new reply)");

    row?.click();
    await until(() => expect(views.chat?.id).toBe(chat));
    await until(() => expect(marked()).toEqual([]));
    expect(views.chats.every((summary) => !summary.unread)).toBe(true);
  });
});
