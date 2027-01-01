// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";
import { BOX } from "../test/box";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

beforeEach(() => vi.resetModules());
afterEach(() => vi.restoreAllMocks());

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** The app on the fake, signed in at `path`, once the settings are read. */
async function start(path: string, scenario: FakeScenario = "signed_in") {
  const app = await startApp(scenario, path);
  await until(() => {
    expect(app.views.settings).not.toBeNull();
    expect(app.views.credits).not.toBeNull();
    const home = app.views.homes.find((h) => h.selected);
    expect(home).toBeDefined();
    expect(home?.new_chat.kind).not.toBe("waiting");
  });
  app.flushSync();
  return app;
}

/** The tasks of the opening that the Debug page's `entry` shows. */
async function tasksShownBy(entry: string, scenario?: FakeScenario) {
  const { target, click, flushSync } = await start("/debug", scenario);
  expect(words(target.querySelector("h1"))).toBe("Debug");
  click(entry);
  expect(location.pathname).toBe("/");
  await until(() => {
    flushSync();
    expect(target.querySelector(".opening")).not.toBeNull();
  });
  return [...target.querySelectorAll(".suggestions button")].map(words);
}

describe("the Debug page, on the fake", () => {
  it("opens with five clicks on the version line at the foot of Settings", {
    timeout: 30_000,
  }, async () => {
    const { target, views, flushSync } = await start("/settings/device");
    const line = target.querySelector<HTMLElement>("#version");
    expect(words(line)).toBe(views.settings?.version);
    expect(words(line)).toMatch(/^lexe\.bot \d+\.\d+\.\d+/);
    for (let i = 0; i < 4; i++) line?.click();
    expect(location.pathname).toBe("/settings/device");
    line?.click();
    flushSync();
    expect(location.pathname).toBe("/debug");
    expect(words(target.querySelector("h1"))).toBe("Debug");
  });

  for (const [scenario, reason] of [
    ["plan_lapsed", "Your plan has lapsed"],
    ["free_day_spent", "Out of credits. More "],
    [
      "free_door",
      "Add an email address in Settings to get 100 free credits each day, or start the plan to go on.",
    ],
    ["home_halted", "Cloud stopped to keep your chats safe"],
  ] as const) {
    it(`keeps the bot and arms neither replay on ${scenario}`, {
      timeout: 30_000,
    }, async () => {
      const { target, flushSync } = await start("/debug", scenario);
      const { Client } = await import("../../wasm/lexe_bot_wasm.js");
      const intents = vi.spyOn(Client.prototype, "dispatch");
      const { newBot } = await import("../bots/newBot.svelte");
      newBot.bot = { name: "Plants", ghost: { color: "lime", shape: "round" } };
      const entries =
        target.querySelectorAll<HTMLButtonElement>(".entries button");
      expect(words(target.querySelector(".debug [role=status]"))).toContain(
        reason,
      );
      expect(entries).toHaveLength(2);
      for (const button of entries) {
        expect(button.disabled).toBe(true);
        button.click();
        flushSync();
        expect(location.pathname).toBe("/debug");
        expect(newBot.bot?.name).toBe("Plants");
      }
      expect(intents).not.toHaveBeenCalledWith(
        expect.objectContaining({ kind: "show_opening" }),
      );
    });
  }

  it("replays while the day's free credits last", {
    timeout: 30_000,
  }, async () => {
    const tasks = await tasksShownBy(
      "Show the first chat again",
      "free_day_left",
    );
    expect(tasks[0]).toBe(
      "Compare the three best-reviewed robot vacuums under $400",
    );
  });

  it("shows the first chat again on a new chat", {
    timeout: 30_000,
  }, async () => {
    const tasks = await tasksShownBy("Show the first chat again");
    expect(tasks[0]).toBe(
      "Compare the three best-reviewed robot vacuums under $400",
    );
  });

  it("leaves an unsent bot behind when replay starts an ordinary chat", {
    timeout: 30_000,
  }, async () => {
    const { target, click, views, flushSync, fill } = await start("/debug");
    const { newBot } = await import("../bots/newBot.svelte");
    newBot.bot = { name: "Shopper", ghost: { color: "lime", shape: "round" } };
    click("Show the first chat again");
    await until(() => {
      flushSync();
      expect(target.querySelector(".opening")).not.toBeNull();
    });
    expect(newBot.bot).toBeNull();
    fill(BOX, "A quick fact");
    target
      .querySelector(BOX)!
      .dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
      );
    await until(() => expect(views.chat?.title).toBe("A quick fact"));
    expect(views.chat?.bot).toBeNull();
    expect(newBot.bot).toBeNull();
  });

  it("shows it as a free account's", { timeout: 30_000 }, async () => {
    const tasks = await tasksShownBy("Show it as a free account");
    expect(tasks[0]).toBe("Plan a long weekend in Lisbon for two");
  });
});
