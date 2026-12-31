// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

describe("a chat's lock, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("shows who can read each chat", { timeout: 30_000 }, async () => {
    const app = await startApp("signed_in");
    const { views } = app;
    await app.shows("Weekly report");
    const rows = () => [
      ...app.target.querySelectorAll<HTMLElement>("a[data-chat]"),
    ];
    const words = (e: Element | null | undefined) =>
      e?.textContent?.replace(/\s+/g, " ").trim();

    // Whatever its level, no chat has a lock in the list.
    expect(new Set(views.chats.map((chat) => chat.level))).toEqual(
      new Set(["tee", "unchecked"]),
    );
    expect(rows()).toHaveLength(views.chats.length);
    expect(rows().filter((row) => row.querySelector(".level"))).toEqual([]);

    /** Opens the chat `title`, then its sheet; the sheet's words. */
    const sheet = async (title: string) => {
      rows()
        .find((row) => row.textContent?.includes(title))
        ?.click();
      await until(() => expect(views.chat?.title).toBe(title));
      app.flushSync();
      const lock = app.target.querySelector<HTMLElement>(".chat-head .level");
      const label = lock?.getAttribute("aria-label");
      lock?.click();
      app.flushSync();
      const dialog = document.querySelector("dialog");
      const lines = [...(dialog?.querySelectorAll("p, a") ?? [])].map(words);
      dialog?.close();
      app.flushSync();
      return { label, lines };
    };

    const lisbon = await sheet("Three days in Lisbon");
    expect(lisbon.label).toBe("Who can read this chat: Only you");
    expect(lisbon.lines[0]).toBe("Only you.");
    expect(lisbon.lines[1]).toMatch(
      /^The model runs in a hardware enclave at Tinfoil\. Cloud checks that enclave before sending anything\. It last checked on .+\.$/,
    );
    expect(lisbon.lines.slice(2)).toEqual([
      "What the agent's tools read in this chat goes to the same enclave.",
      "What was checked",
    ]);

    // The laptop isn't paired, so what it does now isn't known.
    const report = await sheet("Weekly report");
    expect(report).toEqual({
      label: "Who can read this chat: You, and whoever runs the model",
      lines: [
        "You, and whoever runs the model.",
        "Earlier messages in this chat went from Work laptop to the model " +
          "address it was set up with. Nothing was checked there.",
      ],
    });

    // A chat whose level isn't known yet shows no lock.
    views.chat = { ...views.chat!, level: null };
    app.flushSync();
    expect(app.target.querySelector(".chat-head .level")).toBeNull();
  });

  it("closes its sheet back to the lock, or goes to what was checked", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("signed_in");
    const { views } = app;
    await app.shows("Three days in Lisbon");
    [...app.target.querySelectorAll<HTMLElement>("a[data-chat]")]
      .find((row) => row.textContent?.includes("Three days in Lisbon"))
      ?.click();
    await until(() => expect(views.chat?.title).toBe("Three days in Lisbon"));
    app.flushSync();
    const lock = () =>
      app.target.querySelector<HTMLElement>(".chat-head .level")!;
    /** Opens the sheet by a click, which in Safari focuses no button. */
    const open = () => {
      lock().click();
      app.flushSync();
      return document.querySelector("dialog")!;
    };
    const closed = () => {
      app.flushSync();
      expect(document.querySelector("dialog")).toBeNull();
      expect(document.activeElement).toBe(lock());
    };

    // Escape, which nothing in the sheet holds back, as a browser closes it.
    let dialog = open();
    const key = new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    });
    dialog.dispatchEvent(key);
    const cancel = new Event("cancel", { cancelable: true });
    dialog.dispatchEvent(cancel);
    expect(key.defaultPrevented || cancel.defaultPrevented).toBe(false);
    dialog.close();
    closed();

    // A click outside, which targets the dialog itself, and Close.
    open().click();
    closed();
    dialog = open();
    dialog.querySelector<HTMLElement>("[aria-label=Close]")?.click();
    closed();

    // "What was checked" goes to Settings' Verification.
    dialog = open();
    [...dialog.querySelectorAll<HTMLElement>("a")]
      .find((link) => link.textContent?.trim() === "What was checked")
      ?.click();
    await until(() =>
      expect(location.pathname + location.search).toBe(
        "/settings?detail=verification",
      ),
    );
    app.flushSync();
    expect(document.querySelector("dialog")).toBeNull();
    await until(() =>
      expect(document.activeElement?.id).toBe("verification-title"),
    );
  });

  it("locks a new chat's models by the selected home", {
    timeout: 30_000,
  }, async () => {
    // With the laptop paired, whose way to the models is then known.
    const app = await startApp("sandbox_in_force");
    const { views } = app;
    const laptop = () => views.homes.find((h) => h.name === "Work laptop");
    await until(() => expect(laptop()?.level).toBe("unchecked"));
    app.flushSync();
    [...app.target.querySelectorAll<HTMLElement>("button.home-row")]
      .find((row) => row.textContent?.includes("Work laptop"))
      ?.click();
    await until(() => expect(laptop()?.selected).toBe(true));
    app.flushSync();

    app.target.querySelector<HTMLElement>('[aria-label^="Model:"]')?.click();
    const rows = () => [...document.querySelectorAll("[role=menuitemradio]")];
    await until(() => {
      app.flushSync();
      expect(rows().length).toBeGreaterThan(0);
    });
    for (const row of rows()) {
      expect(row.textContent).toContain(
        "(who can read it: you, and whoever runs the model)",
      );
    }
  });
});
