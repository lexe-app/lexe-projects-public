// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";
import { sizeMessageList } from "../test/list";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));
// The test's own saving, which records what the page hands over.
const download = vi.hoisted(() => vi.fn());
vi.mock("../files/download", async (actual) => ({
  ...(await actual<object>()),
  download,
}));

sizeMessageList();

const TITLE = "Tidy Downloads";
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** The app on the fake, with a chat's page open, and its menus. */
async function start() {
  vi.resetModules();
  download.mockClear();
  const app = await startApp("signed_in");
  await app.shows(TITLE);
  [...app.target.querySelectorAll("a")]
    .find((a) => words(a) === TITLE)
    ?.click();
  const chatMenu = 'button[aria-label="Chat actions"]';
  await until(() => expect(app.target.querySelector(chatMenu)).not.toBeNull());

  /** Opens the menu that `label`'s button opens: its items' words. */
  const open = (label: string) => {
    const trigger = app.target.querySelector<HTMLElement>(
      `button[aria-label="${label}"]`,
    );
    if (!trigger) throw new Error(`No ${label}: ${app.text()}`);
    trigger.click();
    app.flushSync();
    const menu = app.target.querySelector(`[role=menu][aria-label="${label}"]`);
    return [...(menu?.querySelectorAll("[role=menuitem]") ?? [])].map(words);
  };
  return { ...app, open };
}

describe("exporting a chat, on the fake", () => {
  it("saves it from the chat's menu and its row's", {
    timeout: 30_000,
  }, async () => {
    const { open, click } = await start();
    const items = ["New chat on this home", "Export", "Delete"];
    expect(open("Chat actions")).toEqual(items);
    click("Export");
    await until(() => expect(download).toHaveBeenCalledTimes(1));
    const [name, text] = download.mock.calls[0];
    expect(name).toBe(`${TITLE}.md`);
    expect(text).toMatch(/^# Tidy Downloads\n\nExported from lexe\.bot\. \d/);

    expect(open(`More for ${TITLE}`)).toEqual(["Rename", "Export", "Delete"]);
    click("Export");
    await until(() => expect(download).toHaveBeenCalledTimes(2));
    expect(download.mock.calls[1]).toEqual([name, text]);
  });

  it("says why it couldn't", { timeout: 30_000 }, async () => {
    const { open, click, shows } = await start();
    const { Client } = await import("../../wasm/lexe_bot_wasm.js");
    const refusal: ErrorView = {
      kind: "other",
      message: "That chat doesn't exist",
    };
    vi.spyOn(Client.prototype, "exportChat").mockImplementationOnce(() => {
      throw refusal;
    });
    open("Chat actions");
    click("Export");
    await shows("That chat doesn't exist");
    expect(download).not.toHaveBeenCalled();
  });
});
