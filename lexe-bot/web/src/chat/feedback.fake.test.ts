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
  "When you send, Lexe's team gets a copy of the current branch of this " +
  "chat as saved on this device. It can include messages, replies, " +
  "model reasoning, saved instructions, and what the agent read and did. " +
  "Uncheck to leave the chat out.";
const FOOT =
  "Feedback includes your account number and app version. " +
  "Leave sensitive details out of your text and screenshots.";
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
const MIB = 1024 * 1024;
/** A screenshot named `name` that says it is `size` bytes, and can't be read. */
function sized(name: string, size: number) {
  const file = screenshot(name);
  Object.defineProperty(file, "size", { value: size });
  file.arrayBuffer = () => Promise.reject(new Error("Read"));
  return file;
}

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

  /** Opens the page of the chat titled `title`. */
  const openChat = async (title = TITLE) => {
    [...app.target.querySelectorAll("a")]
      .find((a) => words(a) === title)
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
  /**
   * Presses Escape, which asks the dialog to close unless its keydown is
   * cancelled, then cancels: whether it may close.
   */
  const pressEscape = () => {
    const key = new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    });
    dialog.dispatchEvent(key);
    const cancel = new Event("cancel", { cancelable: true });
    dialog.dispatchEvent(cancel);
    flushSync();
    return !key.defaultPrevented && !cancel.defaultPrevented;
  };
  /** The control focused. */
  const focused = () =>
    document.activeElement?.getAttribute("aria-label") ??
    words(document.activeElement);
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
    focused,
    closed,
  };
}

describe("sharing feedback, on the fake", () => {
  it("offers the chat in view, from the left bar and each chat's menu", {
    timeout: 30_000,
  }, async () => {
    const { open, openChat, fromBar, fromMenu, sent, flushSync } =
      await start();

    // On a new chat, no chat is offered.
    let shown = await fromBar();
    expect(words(shown.dialog.querySelector("h2"))).toBe("Share feedback");
    const label = shown.dialog.querySelector("label");
    expect(words(label)).toBe("Your feedback");
    expect(label?.htmlFor).toBe(shown.box.id);
    expect(shown.box.placeholder).toBe(
      "Even if it worked, tell us what felt off or took too many steps.",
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

    // Each chat's menu offers it checked and says what Lexe's team gets.
    expect(open(`More for ${TITLE}`)).toEqual([
      "Rename",
      "Export",
      "Share feedback",
      "Delete",
    ]);
    shown = await fromMenu();
    expect(words(shown.checkbox()!.closest("label"))).toBe(INCLUDE);
    expect(shown.checkbox()!.checked).toBe(true);
    expect(shown.lines()).toEqual([INCLUDED, FOOT]);
    expect(shown.button("Send feedback").disabled).toBe(true);
    shown.tick();
    expect(shown.checkbox()!.checked).toBe(false);
    expect(shown.lines()).toEqual([FOOT]);
    // A click on the backdrop, which targets the dialog itself, closes it
    // only while it holds nothing.
    shown.type("Search misses older chats.");
    shown.dialog.click();
    flushSync();
    expect(shown.dialog.open).toBe(true);
    shown.type("");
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
    expect(shown.checkbox()!.checked).toBe(true);
    expect(shown.pressEscape()).toBe(true);
    shown.dialog.close();
    await shown.closed();
    flushSync();

    // The left bar offers the chat open.
    shown = await fromBar();
    expect(words(shown.checkbox()!.closest("label"))).toBe(INCLUDE);
    expect(shown.checkbox()!.checked).toBe(true);
    shown.type("Search misses older chats.");
    shown.button("Cancel").click();
    await shown.closed();
    expect(sent).not.toHaveBeenCalled();
  });

  it("takes pictures only, at most 20, by its button, a paste or a drop", {
    timeout: 30_000,
  }, async () => {
    const { fromBar, flushSync } = await start();
    const shown = await fromBar();

    shown.pick(screenshot("one.png"), screenshot("two.png"));
    expect(shown.thumbnails()).toEqual(["Screenshot 1", "Screenshot 2"]);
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
      "Screenshot 1",
      "Screenshot 2",
      "Screenshot 3",
      "Screenshot 4",
    ]);
    expect(shown.lines()).toContain(
      "Only PNG, JPEG, GIF and WebP pictures can be added.",
    );

    // A file over 32 MiB is refused unread, by its name, or as pasted.
    const large = sized("large.png", 32 * MIB + 1);
    shown.pick(large, screenshot("small.png"));
    expect(shown.thumbnails()).toHaveLength(5);
    expect(shown.lines()).toContain('"large.png" is too large to add.');
    shown.box.dispatchEvent(carrying("paste", [large]));
    flushSync();
    expect(shown.lines()).toContain("A pasted picture is too large to add.");

    // Past 20, the first that fit are added.
    const more = Array.from({ length: 16 }, (_, i) => screenshot(`${i}.png`));
    shown.pick(...more);
    expect(shown.thumbnails()).toHaveLength(20);
    expect(shown.thumbnails().at(-1)).toBe("Screenshot 20");
    expect(shown.count()).toBe("20 of 20");
    expect(shown.lines()).toContain("You can add up to 20 screenshots.");
    expect(shown.button("Add screenshots").disabled).toBe(true);

    // Each removed, focus goes to the one in its place, else the one before
    // it, else to "Add screenshots".
    shown.button("Remove screenshot 1").click();
    await until(() => expect(shown.thumbnails()).toHaveLength(19));
    await until(() => expect(shown.focused()).toBe("Remove screenshot 1"));
    expect(shown.thumbnails().at(-1)).toBe("Screenshot 19");
    expect(shown.count()).toBe("19 of 20");
    expect(shown.button("Add screenshots").disabled).toBe(false);
    shown.button("Remove screenshot 19").click();
    await until(() => expect(shown.focused()).toBe("Remove screenshot 18"));
    for (let left = 18; left > 0; left--) {
      shown.button(`Remove screenshot ${left}`).click();
      await until(() => expect(shown.thumbnails()).toHaveLength(left - 1));
    }
    await until(() => expect(shown.focused()).toBe("Add screenshots"));
  });

  it("takes at most 100 MiB of files together", {
    timeout: 30_000,
  }, async () => {
    const { fromBar, flushSync } = await start();
    const shown = await fromBar();
    const tooMuch = (name: string) =>
      `${name} would make this too large. Remove a screenshot first.`;

    // The file that would pass it is refused unread, named as a chip names
    // it, without its control characters; a smaller one after it fits.
    const long = "screenshot\u0007-of-the-settings-page-on-a-phone.png";
    shown.pick(
      sized("one.png", 30 * MIB),
      sized("two.png", 30 * MIB),
      sized("three.png", 30 * MIB),
      sized(long, 30 * MIB),
      sized("four.png", 10 * MIB),
    );
    expect(shown.thumbnails()).toHaveLength(4);
    expect(shown.lines()).toContain(tooMuch('"screenshot-of-the-s…hone.png"'));

    shown.box.dispatchEvent(carrying("paste", [screenshot("image.png")]));
    flushSync();
    expect(shown.thumbnails()).toHaveLength(4);
    expect(shown.lines()).toContain(tooMuch("A pasted picture"));

    // One removed, there is room again.
    shown.button("Remove screenshot 1").click();
    await until(() => expect(shown.thumbnails()).toHaveLength(3));
    shown.pick(sized("five.png", 30 * MIB));
    expect(shown.thumbnails()).toHaveLength(4);
    expect(shown.lines()).toEqual([FOOT]);
  });

  it("keeps the chat unchecked through edits, a failed send and retry", {
    timeout: 30_000,
  }, async () => {
    const { open, fromMenu, sent, shows, flushSync } = await start();
    open(`More for ${TITLE}`);
    const shown = await fromMenu();
    shown.tick();
    shown.type("The reply stopped halfway.");
    shown.pick(screenshot("one.png"), screenshot("two.png"));
    expect(shown.checkbox()!.checked).toBe(false);

    // A refusal is said, and the form keeps all it held.
    let refuse = (_: ErrorView) => {};
    sent.mockImplementationOnce(
      () => new Promise<void>((_, reject) => (refuse = reject)),
    );
    shown.button("Send feedback").click();
    flushSync();
    const send = shown.button("Sending");
    expect(send.getAttribute("aria-disabled")).toBe("true");
    // A second press sends nothing more.
    send.click();
    flushSync();
    expect(shown.box.disabled).toBe(true);
    expect(shown.checkbox()!.disabled).toBe(true);
    expect(shown.button("Add screenshots").disabled).toBe(true);
    expect(shown.button("Cancel").disabled).toBe(true);
    expect(shown.pressEscape()).toBe(false);
    expect(shown.pressEscape()).toBe(false);
    shown.dialog.click();
    flushSync();
    expect(shown.dialog.open).toBe(true);

    // The pictures are read before the send starts.
    await until(() =>
      expect(sent).toHaveBeenCalledExactlyOnceWith(
        "The reply stopped halfway.",
        [PNG, PNG],
        undefined,
      ),
    );
    const spent = "You have sent a lot of feedback today. Try again tomorrow.";
    refuse({ kind: "rate_limited", message: spent });
    await until(() => expect(shown.lines()).toContain(spent));
    expect(shown.box.disabled).toBe(false);
    expect(shown.box.value).toBe("The reply stopped halfway.");
    expect(shown.thumbnails()).toEqual(["Screenshot 1", "Screenshot 2"]);
    expect(shown.checkbox()!.checked).toBe(false);
    expect(shown.lines()).not.toContain(INCLUDED);
    expect(sent).toHaveBeenCalledTimes(1);

    // Sent again, on the fake: it closes and says so.
    shown.button("Send feedback").click();
    await shown.closed();
    await shows("Sent. Thank you.");
    expect(sent).toHaveBeenCalledTimes(2);
    expect(sent).toHaveBeenLastCalledWith(
      "The reply stopped halfway.",
      [PNG, PNG],
      undefined,
    );
  });

  it("says why a file can't be read, and a failure once the form is gone", {
    timeout: 30_000,
  }, async () => {
    const { fromBar, sent, shows, flushSync } = await start();
    let shown = await fromBar();
    // A file moved since it was picked can't be read.
    const moved = screenshot("moved.png");
    moved.arrayBuffer = () => Promise.reject(new Error("NotReadableError"));
    shown.pick(screenshot("one.png"), moved);
    shown.button("Send feedback").click();
    const unread = "Couldn't read screenshot 2. Remove it and add it again.";
    await until(() => expect(shown.lines()).toContain(unread));
    expect(sent).not.toHaveBeenCalled();
    expect(shown.thumbnails()).toHaveLength(2);
    shown.button("Cancel").click();
    await shown.closed();

    // A send whose form is gone says how it ended in a toast.
    shown = await fromBar();
    shown.type("Hi");
    let refuse = (_: ErrorView) => {};
    sent.mockImplementationOnce(
      () => new Promise<void>((_, reject) => (refuse = reject)),
    );
    shown.button("Send feedback").click();
    await until(() => expect(sent).toHaveBeenCalledTimes(1));
    shown.dialog.close();
    await shown.closed();
    flushSync();
    const spent = "You have sent a lot of feedback today. Try again tomorrow.";
    refuse({ kind: "rate_limited", message: spent });
    await shows(spent);
  });

  it("sends the offered chat even when the underlying chat closes", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, open, openChat, fromMenu, sent, chat, shows } =
      await start();
    const other = views.chats.find((c) => c.title === "Three days in Lisbon")!;
    await openChat(other.title);
    await until(() => expect(views.chat?.id).toBe(other.id));
    open(`More for ${TITLE}`);
    const shown = await fromMenu();
    dispatch({ kind: "open_chat", chat: null });
    await until(() => expect(views.chat).toBeNull());
    expect(words(shown.checkbox()!.closest("label"))).toBe(INCLUDE);
    expect(shown.checkbox()!.checked).toBe(true);
    shown.type("Its reply was cut off.");
    shown.button("Send feedback").click();
    await shown.closed();
    await shows("Sent. Thank you.");
    expect(other.id).not.toBe(chat.id);
    expect(sent).toHaveBeenCalledExactlyOnceWith(
      "Its reply was cut off.",
      [],
      chat.id,
    );
  });

  it("sends no chat if the device does not hold it", {
    timeout: 30_000,
  }, async () => {
    const { views, chat, open, fromMenu, sent, shows, flushSync } =
      await start();
    views.chats = views.chats.map((c) =>
      c.id === chat.id ? { ...c, held: false } : c,
    );
    flushSync();
    open(`More for ${TITLE}`);
    const shown = await fromMenu();
    expect(shown.checkbox()).toBeNull();
    expect(shown.lines()).toEqual([FOOT]);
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
