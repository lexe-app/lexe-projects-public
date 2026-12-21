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

sizeMessageList();

const TITLE = "Tidy Downloads";
const INCLUDE = `Include the chat "${TITLE}"`;
const INCLUDED =
  "Lexe's team will be able to read this whole chat: every message and " +
  "reply, and what the agent read and did in it.";
const FOOT =
  "Lexe can't read your chats. This sends only what you put here, with " +
  "your account number and app version.";
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** A plain white picture, 1 pixel square. */
const PNG = Uint8Array.from(
  atob(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4//8/AAX+Av4N70a4AAAAAElFTkSuQmCC",
  ),
  (c) => c.charCodeAt(0),
);
const screenshot = (name: string) =>
  new File([PNG], name, { type: "image/png" });

/**
 * Event `type`, carrying `files` and `types`, as a drag or a paste does.
 */
function carrying(type: string, files: File[], types = ["Files"]) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  const data = { files, types, getData: () => "" };
  Object.defineProperty(event, "dataTransfer", { value: data });
  Object.defineProperty(event, "clipboardData", { value: data });
  return event;
}

/** The app on the fake, at `path`, and its menus and the form. */
async function start(path = "/") {
  vi.resetModules();
  const app = await startApp("signed_in", path);
  await app.shows(TITLE);
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  const sent = vi.spyOn(Client.prototype, "sendFeedback");
  const chat = app.views.chats.find((summary) => summary.title === TITLE)!;

  /** Opens the chat's page. */
  const openChat = async () => {
    [...app.target.querySelectorAll("a")]
      .find((a) => words(a) === TITLE)
      ?.click();
    const chatMenu = 'button[aria-label="Chat actions"]';
    await until(() =>
      expect(app.target.querySelector(chatMenu)).not.toBeNull(),
    );
  };
  /** Opens the menu that `label`'s button opens: its items' words. */
  const open = (label: string) => {
    app.target
      .querySelector<HTMLElement>(`button[aria-label="${label}"]`)!
      .click();
    app.flushSync();
    return [...menu().querySelectorAll("[role=menuitem]")].map(words);
  };
  const menu = () => app.target.querySelector("[role=menu]")!;
  /** Opens the form by the open menu's item. */
  const fromMenu = async () => {
    [...menu().querySelectorAll<HTMLElement>("[role=menuitem]")]
      .find((item) => words(item) === "Share feedback")!
      .click();
    return await form();
  };
  /** Opens the form by the left bar's row. */
  const fromBar = async () => {
    app.target.querySelector<HTMLElement>(".foot button.feedback")!.click();
    return await form();
  };
  return { ...app, sent, chat, openChat, open, fromMenu, fromBar };
}

/** The form, once it shows, and its controls. */
async function form() {
  const { flushSync } = await import("svelte");
  const shown = () =>
    document.querySelector<HTMLDialogElement>("body > dialog");
  await until(() => expect(shown()?.open).toBe(true));
  const dialog = shown()!;
  const box = dialog.querySelector("textarea")!;
  const button = (name: string) =>
    [...dialog.querySelectorAll("button")].find(
      (b) => (b.getAttribute("aria-label") ?? words(b)) === name,
    )!;
  const checkbox = () =>
    dialog.querySelector<HTMLInputElement>("input[type=checkbox]");
  const lines = () => [...dialog.querySelectorAll("p")].map(words);
  const thumbnails = () =>
    [...dialog.querySelectorAll("img")].map((img) => img.alt);
  const count = () => words(dialog.querySelector(".add .muted"));

  const type = (text: string) => {
    box.value = text;
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  /** Picks `files` with "Add screenshots"' picker. */
  const pick = (...files: File[]) => {
    const picker = dialog.querySelector<HTMLInputElement>("input[type=file]")!;
    Object.defineProperty(picker, "files", {
      value: files,
      configurable: true,
    });
    picker.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
  };
  const tick = () => {
    checkbox()!.click();
    flushSync();
  };
  /** Presses Escape, which asks the dialog to close: whether it may. */
  const pressEscape = () => {
    const cancel = new Event("cancel", { cancelable: true });
    dialog.dispatchEvent(cancel);
    flushSync();
    return !cancel.defaultPrevented;
  };
  const closed = () =>
    until(() => expect(document.querySelector("body > dialog")).toBeNull());
  return {
    dialog,
    box,
    button,
    checkbox,
    lines,
    thumbnails,
    count,
    type,
    pick,
    tick,
    pressEscape,
    closed,
  };
}

describe("sharing feedback, on the fake", () => {
  it("offers the chat in view, from the left bar and each chat's menu", {
    timeout: 30_000,
  }, async () => {
    const { open, openChat, fromBar, fromMenu, flushSync } = await start();

    // On a new chat, no chat is offered.
    let shown = await fromBar();
    expect(words(shown.dialog.querySelector("h2"))).toBe("Share feedback");
    expect(words(shown.dialog.querySelector("label"))).toBe("Your feedback");
    expect(shown.box.placeholder).toBe(
      "What happened, and what did you expect?",
    );
    expect(shown.checkbox()).toBeNull();
    expect(shown.lines()).toEqual([FOOT]);
    expect([...shown.dialog.querySelectorAll("button")].map(words)).toEqual([
      "Add screenshots",
      "Cancel",
      "Send feedback",
    ]);
    expect(shown.button("Send feedback").disabled).toBe(true);
    shown.button("Cancel").click();
    await shown.closed();

    // Each chat's menu offers it, never ticked; once ticked, it says what
    // Lexe's team will read.
    expect(open(`More for ${TITLE}`)).toEqual([
      "Rename",
      "Export",
      "Share feedback",
      "Delete",
    ]);
    shown = await fromMenu();
    expect(words(shown.checkbox()!.closest("label"))).toBe(INCLUDE);
    expect(shown.checkbox()!.checked).toBe(false);
    expect(shown.lines()).toEqual([FOOT]);
    shown.tick();
    expect(shown.lines()).toEqual([INCLUDED, FOOT]);
    // A click on the backdrop targets the dialog itself.
    shown.dialog.click();
    await shown.closed();

    await openChat();
    expect(open("Chat actions")).toEqual([
      "New chat on this home",
      "Export",
      "Share feedback",
      "Delete",
    ]);
    shown = await fromMenu();
    expect(shown.checkbox()!.checked).toBe(false);
    expect(shown.pressEscape()).toBe(true);
    shown.dialog.close();
    await shown.closed();
    flushSync();

    // The left bar offers the chat open.
    shown = await fromBar();
    expect(words(shown.checkbox()!.closest("label"))).toBe(INCLUDE);
  });

  it("takes pictures only, at most 20, by its button, a paste or a drop", {
    timeout: 30_000,
  }, async () => {
    const { fromBar, flushSync } = await start();
    const shown = await fromBar();

    shown.pick(screenshot("one.png"), screenshot("two.png"));
    expect(shown.thumbnails()).toEqual(["one.png", "two.png"]);
    expect(shown.count()).toBe("2 of 20");
    expect(shown.button("Send feedback").disabled).toBe(false);

    const paste = carrying("paste", [screenshot("image.png")]);
    shown.box.dispatchEvent(paste);
    flushSync();
    expect(paste.defaultPrevented).toBe(true);
    // A paste that holds text is a paste of the text.
    const text = carrying(
      "paste",
      [screenshot("copied.png")],
      ["Files", "text/plain"],
    );
    shown.box.dispatchEvent(text);
    expect(text.defaultPrevented).toBe(false);

    const drop = carrying("drop", [
      screenshot("dropped.png"),
      new File(["notes"], "notes.txt", { type: "text/plain" }),
    ]);
    shown.dialog.dispatchEvent(drop);
    flushSync();
    expect(drop.defaultPrevented).toBe(true);
    expect(shown.thumbnails()).toEqual([
      "one.png",
      "two.png",
      "image.png",
      "dropped.png",
    ]);
    expect(shown.lines()).toContain(
      "Only PNG, JPEG, GIF and WebP pictures can be added.",
    );

    // Past 20, the first that fit are added.
    const more = Array.from({ length: 17 }, (_, i) => screenshot(`${i}.png`));
    shown.pick(...more);
    expect(shown.thumbnails()).toHaveLength(20);
    expect(shown.thumbnails().at(-1)).toBe("15.png");
    expect(shown.count()).toBe("20 of 20");
    expect(shown.lines()).toContain("You can add up to 20 screenshots.");
    expect(shown.button("Add screenshots").disabled).toBe(true);

    shown.button("Remove one.png").click();
    flushSync();
    expect(shown.thumbnails()).toHaveLength(19);
    expect(shown.thumbnails()[0]).toBe("two.png");
    expect(shown.count()).toBe("19 of 20");
    expect(shown.button("Add screenshots").disabled).toBe(false);
  });

  it("holds all while it sends, and keeps it when the send fails", {
    timeout: 30_000,
  }, async () => {
    const { open, fromMenu, sent, chat, shows, flushSync } = await start();
    open(`More for ${TITLE}`);
    const shown = await fromMenu();
    shown.type("The reply stopped halfway.");
    shown.pick(screenshot("one.png"), screenshot("two.png"));
    shown.tick();

    // A refusal is said, and the form keeps all it held.
    let refuse = (_: ErrorView) => {};
    sent.mockImplementationOnce(
      () => new Promise<void>((_, reject) => (refuse = reject)),
    );
    shown.button("Send feedback").click();
    flushSync();
    const send = shown.button("Sending");
    expect(send.getAttribute("aria-disabled")).toBe("true");
    expect(shown.box.disabled).toBe(true);
    expect(shown.checkbox()!.disabled).toBe(true);
    expect(shown.button("Add screenshots").disabled).toBe(true);
    expect(shown.button("Cancel").disabled).toBe(true);
    expect(shown.pressEscape()).toBe(false);
    shown.dialog.click();
    flushSync();
    expect(shown.dialog.open).toBe(true);

    // The pictures are read before the send starts.
    await until(() => expect(sent).toHaveBeenCalledTimes(1));
    const spent = "You have sent a lot of feedback today. Try again tomorrow.";
    refuse({ kind: "rate_limited", message: spent });
    await until(() => expect(shown.lines()).toContain(spent));
    expect(shown.box.disabled).toBe(false);
    expect(shown.box.value).toBe("The reply stopped halfway.");
    expect(shown.thumbnails()).toEqual(["one.png", "two.png"]);
    expect(shown.checkbox()!.checked).toBe(true);

    // Sent again, on the fake: it closes and says so.
    shown.button("Send feedback").click();
    await shown.closed();
    await shows("Sent. Thank you.");
    const picture = (name: string) => ({
      name,
      mediaType: "image/png",
      data: PNG,
    });
    expect(sent).toHaveBeenLastCalledWith(
      "The reply stopped halfway.",
      [picture("one.png"), picture("two.png")],
      chat.id,
    );
  });

  it("sends no chat unless ticked", { timeout: 30_000 }, async () => {
    const { open, fromMenu, sent, shows } = await start();
    open(`More for ${TITLE}`);
    const shown = await fromMenu();
    shown.type("Search could find older chats.");
    shown.button("Send feedback").click();
    await shown.closed();
    await shows("Sent. Thank you.");
    expect(sent).toHaveBeenCalledExactlyOnceWith(
      "Search could find older chats.",
      [],
      undefined,
    );
  });
});
