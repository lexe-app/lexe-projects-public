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

/**
 * The dialog that asks which file, once a menu's Export opens it: its
 * choices' radios, and a button by its words.
 */
async function asked() {
  const shown = () =>
    document.querySelector<HTMLDialogElement>("body > dialog");
  await until(() => expect(shown()?.open).toBe(true));
  const dialog = shown()!;
  const radios = [
    ...dialog.querySelectorAll<HTMLInputElement>("input[type=radio]"),
  ];
  const button = (name: string) =>
    [...dialog.querySelectorAll("button")].find((b) => words(b) === name)!;
  return { dialog, radios, button };
}

/** The client's export, watched: what each call asked for. */
async function watchExport() {
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  return vi.spyOn(Client.prototype, "exportChat");
}

describe("exporting a chat, on the fake", () => {
  it("asks which file from the chat's menu and its row's", {
    timeout: 30_000,
  }, async () => {
    const { open, click, flushSync } = await start();
    const exported = await watchExport();

    expect(open("Chat actions")).toEqual([
      "New chat on this home",
      "Export",
      "Share feedback",
      "Delete",
    ]);
    click("Export");
    const { dialog, radios, button } = await asked();
    expect(words(dialog.querySelector("h2"))).toBe("Export chat");
    const said = (selector: string) =>
      [...dialog.querySelectorAll(selector)].map(words);
    expect(said("label .name")).toEqual(["Normal", "Debug"]);
    expect(said("label .line")).toEqual([
      "The messages, and each tool by name.",
      "Also each tool's input and result, the model's reasoning, and its " +
        "instructions. May hold the contents of mail and files that the " +
        "chat read.",
    ]);
    // One group of radios, Normal chosen and focused.
    expect(new Set(radios.map((r) => r.name)).size).toBe(1);
    expect(radios.map((r) => r.checked)).toEqual([true, false]);
    expect(document.activeElement).toBe(radios[0]);
    expect(said("button")).toEqual(["Cancel", "Export"]);
    button("Cancel").click();
    flushSync();
    expect(document.querySelector("body > dialog")).toBeNull();

    expect(open(`More for ${TITLE}`)).toEqual([
      "Rename",
      "Export",
      "Share feedback",
      "Delete",
    ]);
    click("Export");
    // A click on the backdrop targets the dialog itself.
    (await asked()).dialog.click();
    flushSync();
    expect(document.querySelector("body > dialog")).toBeNull();
    expect(exported).not.toHaveBeenCalled();
    expect(download).not.toHaveBeenCalled();
  });

  it("saves the Normal file on Export, or on Enter", {
    timeout: 30_000,
  }, async () => {
    const { open, click } = await start();
    const exported = await watchExport();

    open("Chat actions");
    click("Export");
    (await asked()).button("Export").click();
    await until(() => expect(download).toHaveBeenCalledTimes(1));
    expect(exported).toHaveBeenCalledExactlyOnceWith(
      expect.any(String),
      "normal",
    );
    const [name, text] = download.mock.calls[0];
    expect(name).toBe(`${TITLE}.md`);
    expect(text).toMatch(/^# Tidy Downloads\n\nExported from lexe\.bot\. \d/);

    open(`More for ${TITLE}`);
    click("Export");
    const { radios } = await asked();
    radios[0].dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await until(() => expect(download).toHaveBeenCalledTimes(2));
    expect(exported).toHaveBeenLastCalledWith(
      exported.mock.calls[0][0],
      "normal",
    );
    expect(download.mock.calls[1]).toEqual([name, text]);
  });

  it("saves the Debug file once Debug is chosen", {
    timeout: 30_000,
  }, async () => {
    const { open, click, flushSync } = await start();
    const exported = await watchExport();

    open("Chat actions");
    click("Export");
    const { dialog, radios, button } = await asked();
    dialog.querySelectorAll("label")[1].click();
    flushSync();
    expect(radios.map((r) => r.checked)).toEqual([false, true]);
    button("Export").click();
    await until(() => expect(download).toHaveBeenCalledTimes(1));
    expect(exported).toHaveBeenCalledExactlyOnceWith(
      expect.any(String),
      "debug",
    );
    const [name, text] = download.mock.calls[0];
    expect(name).toBe(`${TITLE} (debug).md`);
    expect(text).toMatch(
      /^# Tidy Downloads\n\nExported from lexe\.bot with debug details\. \d/,
    );

    // Each time, it opens on Normal.
    open("Chat actions");
    click("Export");
    expect((await asked()).radios.map((r) => r.checked)).toEqual([true, false]);
  });

  it("says why it couldn't", { timeout: 30_000 }, async () => {
    const { open, click, shows } = await start();
    const refusal: ErrorView = {
      kind: "other",
      message: "That chat doesn't exist",
    };
    (await watchExport()).mockImplementationOnce(() => {
      throw refusal;
    });
    open("Chat actions");
    click("Export");
    (await asked()).button("Export").click();
    await shows("That chat doesn't exist");
    expect(download).not.toHaveBeenCalled();
  });
});
