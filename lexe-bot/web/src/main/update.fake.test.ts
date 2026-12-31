// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** The app on the fake's `scenario` at `path`, once the update shows. */
async function start(scenario: FakeScenario, path: string) {
  const app = await startApp(scenario, path);
  const { target, flushSync, views } = app;
  /** A home's row in the sidebar, pill, notices and all. */
  const row = (name: string) =>
    [...target.querySelectorAll(".sidebar .home")].find(
      (row) => words(row.querySelector(".home-name")) === name,
    )!;
  /** A home's card in Settings. */
  const card = () => target.querySelector<HTMLElement>(".detail .home")!;
  const { navigate } = await import("../lib/router.svelte");
  const { detailPath } = await import("../settings/places");
  const open = (kind: "cloud" | "machine") => {
    const home = views.homes.find((home) => home.kind === kind)!;
    navigate(detailPath(`home/${home.id}`));
    flushSync();
  };
  /** The button named `name` within `within`. */
  const control = (within: Element, name: string) =>
    [...within.querySelectorAll<HTMLElement>("button")].find(
      (button) => words(button) === name,
    );
  await until(() => {
    flushSync();
    expect(
      views.homes.find((home) => home.kind === "machine")?.update,
    ).toBeTruthy();
    if (path === "/")
      expect(row("Work laptop")?.querySelector(".update")).not.toBeNull();
    else expect(target.querySelector(".overview")).not.toBeNull();
  });
  if (path !== "/") open("machine");
  return { ...app, row, card, control, open };
}

describe("a machine home's ready update, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("shows under the home in the sidebar, and restarts it", {
    timeout: 30_000,
  }, async () => {
    const { target, flushSync, row, control } = await start(
      "update_ready",
      "/",
    );
    const laptop = row("Work laptop");
    expect([...laptop.querySelectorAll(".update p")].map(words)).toEqual([
      "Update ready",
    ]);
    expect(row("Cloud").querySelector(".update")).toBeNull();
    // Not on the chat page: an update is no reason to interrupt a chat.
    expect(target.querySelector(".chat-page")?.textContent).not.toMatch(
      /update/i,
    );

    // Pressed, it restarts, with no chat running: the home connects, with
    // the notice gone, then comes back online.
    control(laptop, "Restart to update")?.click();
    await until(() => {
      flushSync();
      const button = control(laptop, "Restarting");
      expect(button?.querySelector(".spinner")).not.toBeNull();
    });
    const pill = () => words(row("Work laptop").querySelector(".pill"));
    await until(() => {
      flushSync();
      expect(pill()).toBe("Connecting");
    });
    expect(target.querySelector(".update")).toBeNull();
    await until(() => {
      flushSync();
      expect(pill()).toBe("Online");
    });
    expect(target.querySelector(".update")).toBeNull();
    expect(target.querySelector(".toast")).toBeNull();
  });

  it("shows in full in the home's card in Settings", {
    timeout: 30_000,
  }, async () => {
    const { card, control, open } = await start(
      "update_ready",
      "/settings/homes",
    );
    const laptop = card();
    expect([...laptop.querySelectorAll(".update p")].map(words)).toEqual([
      "Update ready",
      "lexebot 0.1.1-8f3c2a91d5e7 is downloaded. Restarting takes a few " +
        "seconds.",
    ]);
    expect(control(laptop, "Restart to update")).toBeDefined();
    open("cloud");
    expect(card().querySelector(".update")).toBeNull();
  });

  it("says why a refused restart failed, and offers it again", {
    timeout: 30_000,
  }, async () => {
    const { target, flushSync, card, control } = await start(
      "update_refused",
      "/settings/homes",
    );
    const laptop = card();
    control(laptop, "Restart to update")?.click();
    await until(() => {
      flushSync();
      expect(control(laptop, "Restarting")).toBeDefined();
    });
    await until(() => {
      flushSync();
      expect(words(target.querySelector(".toast"))).toContain(
        "Failed to switch to lexebot 0.1.1-8f3c2a91d5e7: Another update " +
          "of lexebot runs",
      );
    });
    expect(control(laptop, "Restart to update")).toBeDefined();
    expect(control(laptop, "Restarting")).toBeUndefined();
    expect(words(laptop.querySelector(".pill"))).toBe("Online");
  });
});
