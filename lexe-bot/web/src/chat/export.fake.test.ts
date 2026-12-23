// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import type { ErrorView, ExportParts } from "../../wasm/lexe_bot_wasm.js";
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

/** The parts asked for with nothing ticked. */
const NONE: ExportParts = {
  details: false,
  instructions: false,
  thinking: false,
  tools: false,
};

/**
 * The dialog that asks what the file holds, once a menu's Export opens it:
 * its checkboxes, and a button by its words.
 */
async function asked() {
  const shown = () =>
    document.querySelector<HTMLDialogElement>("body > dialog");
  await until(() => expect(shown()?.open).toBe(true));
  const dialog = shown()!;
  const boxes = [
    ...dialog.querySelectorAll<HTMLInputElement>("input[type=checkbox]"),
  ];
  const ticked = () => boxes.map((box) => box.checked);
  const button = (name: string) =>
    [...dialog.querySelectorAll("button")].find((b) => words(b) === name)!;
  return { dialog, boxes, ticked, button };
}

/** The client's export, watched: what each call asked for. */
async function watchExport() {
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  return vi.spyOn(Client.prototype, "exportChat");
}

describe("exporting a chat, on the fake", () => {
  it("asks what the file holds from the chat's menu and its row's", {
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
    const { dialog, boxes, ticked, button } = await asked();
    expect(words(dialog.querySelector("h2"))).toBe("Export chat");
    const said = (selector: string) =>
      [...dialog.querySelectorAll(selector)].map(words);
    expect(said("p")).toEqual([
      "The file holds your messages and the agent's answers.",
    ]);
    expect(said("fieldset > legend")).toEqual(["Also include"]);
    expect(said("label .name")).toEqual([
      "Thinking",
      "Tool use",
      "Model's instructions",
      "Technical details",
    ]);
    expect(said("label .line")).toEqual([
      "The agent's reasoning.",
      "Each tool the agent used, with its input and result. May hold the " +
        "contents of mail and files that the chat read.",
      "What the computer gives the model before the chat starts: its " +
        "instructions and its tools.",
      "Each step's time and id, each answer's model and token counts, and " +
        "how each turn ended.",
    ]);
    // Nothing ticked, and the first box focused.
    expect(ticked()).toEqual([false, false, false, false]);
    expect(document.activeElement).toBe(boxes[0]);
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

  it("saves the messages alone on Export, or on Enter", {
    timeout: 30_000,
  }, async () => {
    const { open, click } = await start();
    const exported = await watchExport();

    open("Chat actions");
    click("Export");
    (await asked()).button("Export").click();
    await until(() => expect(download).toHaveBeenCalledTimes(1));
    expect(exported).toHaveBeenCalledExactlyOnceWith(expect.any(String), NONE);
    const [name, text] = download.mock.calls[0];
    expect(name).toBe(`${TITLE}.md`);
    expect(text).toMatch(/^# Tidy Downloads\n\nExported from lexe\.bot\. \d/);

    open(`More for ${TITLE}`);
    click("Export");
    const { boxes } = await asked();
    boxes[0].dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await until(() => expect(download).toHaveBeenCalledTimes(2));
    expect(exported).toHaveBeenLastCalledWith(exported.mock.calls[0][0], NONE);
    expect(download.mock.calls[1]).toEqual([name, text]);
  });

  it("saves the parts ticked, and opens with none again", {
    timeout: 30_000,
  }, async () => {
    const { open, click, flushSync } = await start();
    const exported = await watchExport();
    /** Exports with the boxes at `indexes` ticked, by a click on each row. */
    const exportWith = async (indexes: number[]) => {
      const before = download.mock.calls.length;
      open("Chat actions");
      click("Export");
      const { dialog, ticked, button } = await asked();
      expect(ticked()).toEqual([false, false, false, false]);
      const rows = dialog.querySelectorAll("label");
      for (const i of indexes) rows[i].click();
      flushSync();
      expect(ticked()).toEqual([0, 1, 2, 3].map((i) => indexes.includes(i)));
      button("Export").click();
      await until(() => expect(download).toHaveBeenCalledTimes(before + 1));
      const [name, text] = download.mock.calls[before];
      expect(name).toBe(`${TITLE}.md`);
      return {
        parts: exported.mock.lastCall?.[1],
        line: text.split("\n")[2],
        text,
      };
    };

    // Each row ticks its own part, and no other.
    const each: [keyof ExportParts, string][] = [
      ["thinking", "thinking"],
      ["tools", "tool use"],
      ["instructions", "the model's instructions"],
      ["details", "technical details"],
    ];
    for (const [i, [part, name]] of each.entries()) {
      const { parts, line, text } = await exportWith([i]);
      expect(parts).toEqual({ ...NONE, [part]: true });
      expect(line).toContain(`Exported from lexe.bot with ${name}. `);
      // The fake's homes save no copy of what they give the model.
      const noCopy =
        "\n\n## What the computer gives the model\n\n" +
        "This device holds no copy of the model's instructions.\n";
      expect(text.endsWith(noCopy)).toBe(part === "instructions");
    }

    const { parts, line } = await exportWith([0, 1]);
    expect(parts).toEqual({ ...NONE, thinking: true, tools: true });
    expect(line).toContain(
      "Exported from lexe.bot with thinking and tool use. ",
    );

    open("Chat actions");
    click("Export");
    expect((await asked()).ticked()).toEqual([false, false, false, false]);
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
