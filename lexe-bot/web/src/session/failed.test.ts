// @vitest-environment happy-dom
import { type Component, flushSync } from "svelte";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { Client, Intent, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

// The app, its session set by hand, and the intents it sends.
let App: Component;
let views: { session: SessionView | null };
const sent: Intent[] = [];
beforeAll(async () => {
  history.replaceState(null, "", "/");
  App = (await import("../App.svelte")).default;
  const app = await import("../lib/views.svelte");
  views = app.views;
  app.connect({
    subscribe() {},
    dispatch: (intent: Intent) => sent.push(intent),
  } as unknown as Client);
});
afterEach(() => {
  sent.length = 0;
});

/** The failure screen, with `unreadable` and the core's `message`. */
function show(unreadable: boolean, message = "A newer lexe.bot wrote it") {
  views.session = {
    kind: "failed",
    error: { kind: "other", message },
    unreadable,
  };
  const shown = render(App, {});
  const buttons = () =>
    [...shown.target.querySelectorAll("button")].map((b) =>
      b.textContent?.trim(),
    );
  return { ...shown, buttons };
}

/** Presses `name` in the confirmation, open, and lets the answer settle. */
async function answer(name: string) {
  const dialog = document.querySelector("dialog");
  expect(dialog?.open).toBe(true);
  [...(dialog?.querySelectorAll("button") ?? [])]
    .find((b) => b.textContent?.trim() === name)
    ?.click();
  await new Promise((resolve) => setTimeout(resolve));
  flushSync();
  expect(document.querySelector("dialog")).toBeNull();
}

describe("the failure screen", () => {
  it("offers to reset this browser when what it keeps is unreadable", () => {
    const { text, buttons } = show(true);
    expect(text()).toContain(
      "lexe.bot couldn't read what this browser keeps for it. A newer " +
        "version of lexe.bot may have written the data, so reload the page " +
        "first. If reloading doesn't help, you can reset this browser. A " +
        "newer lexe.bot wrote it",
    );
    expect(buttons()).toEqual(["Reload", "Reset this browser"]);
  });

  it("asks first, and resets once on Reset alone", async () => {
    const { click, control } = show(true);
    click("Reset this browser");
    const dialog = document.querySelector("dialog");
    expect(dialog?.textContent).toContain("Reset this browser?");
    expect(dialog?.textContent).toContain(
      "Messages that hadn't been sent from here are lost.",
    );
    await answer("Cancel");
    expect(sent).toEqual([]);
    expect(control("Reset this browser")).toHaveProperty("disabled", false);

    click("Reset this browser");
    await answer("Reset");
    expect(sent).toEqual([{ kind: "reset_device" }]);
    expect(control("Reset this browser")).toHaveProperty("disabled", true);
    expect(control("Reload")).toHaveProperty("disabled", false);
  });

  it("can reset again once a reset fails", async () => {
    const { click, control, text } = show(true);
    click("Reset this browser");
    await answer("Reset");

    views.session = {
      kind: "failed",
      error: { kind: "other", message: "Storage error: it failed" },
      unreadable: true,
    };
    flushSync();
    expect(text()).toContain("Storage error: it failed");
    expect(control("Reset this browser")).toHaveProperty("disabled", false);
  });

  it("offers Reload alone otherwise", () => {
    const { text, buttons } = show(false, "A bug");
    expect(text()).toContain(
      "This browser's copy of your account couldn't be read. Reloading " +
        "tries again. Nothing is lost on lexe.bot's server. A bug",
    );
    expect(buttons()).toEqual(["Reload"]);
  });
});
