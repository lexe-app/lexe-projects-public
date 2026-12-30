// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { BOX, boxText, fillBox } from "../test/box";
import { startFake } from "../test/fake";
import { sizeMessageList } from "../test/list";

// The confirmation, as the user agrees to it.
vi.mock("../ui/confirm", () => ({ confirmDialog: async () => true }));

const until = (check: () => void, timeout = 10_000) =>
  vi.waitFor(check, { timeout, interval: 5 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

const IMAGE_LINE =
  "This model can't see images, so it gets the file but not the picture.";

sizeMessageList();

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
});

/** A file of `size` bytes, or holding `text`. */
function file(name: string, { text = "hello", type = "", size = 0 } = {}) {
  const made = new File([text], name, { type });
  if (size) Object.defineProperty(made, "size", { value: size });
  return made;
}

/**
 * Event `type`, carrying `files` and `types`, and `text` as its plain text,
 * as a drag or a paste does.
 */
function carrying(type: string, files: File[], types = ["Files"], text = "") {
  const event = new Event(type, { bubbles: true, cancelable: true });
  const data = { files, types, getData: () => text };
  Object.defineProperty(event, "dataTransfer", { value: data });
  Object.defineProperty(event, "clipboardData", { value: data });
  return event;
}

/** The fake in `scenario`, on a new chat's page, and its controls. */
async function start(scenario: FakeScenario = "connections_none") {
  vi.resetModules();
  const { views, dispatch } = await startFake(scenario);
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  await until(() => expect(views.credits).not.toBeNull());
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");

  const target = document.body.appendChild(document.createElement("div"));
  const route = { page: "chat", chat: null } as const;
  const app = mount(Main, {
    target,
    props: { route, account: session.account },
  });
  unmountApp = () => unmount(app);
  flushSync();

  const page = () => target.querySelector(".chat-page")!;
  const composer = () => page().querySelector(".composer")!;
  const box = () => composer().querySelector(BOX)!;
  const control = (name: string, within: Element = target) =>
    [...within.querySelectorAll<HTMLButtonElement>("button")].find(
      (e) => (e.getAttribute("aria-label") ?? words(e)) === name,
    );
  const send = () => control("Send", composer())!;
  /** The composer's chips, and its lines under them. */
  const chips = () => [...composer().querySelectorAll(".files li")].map(words);
  const lines = () => [...composer().querySelectorAll("p")].map(words);
  /** Picks `files` with the attach button's picker. */
  const pick = (...files: File[]) => {
    const picker = composer().querySelector<HTMLInputElement>("input")!;
    Object.defineProperty(picker, "files", {
      value: files,
      configurable: true,
    });
    picker.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
  };
  const type = (text: string) => {
    fillBox(box(), text);
    flushSync();
  };
  /** Pastes `text` into the box. */
  const paste = (text: string) => {
    const event = carrying("paste", [], ["text/plain"], text);
    box().dispatchEvent(event);
    flushSync();
    return event;
  };
  /** Waits for `count` chips, each uploaded. */
  const uploaded = (count: number) =>
    until(() => {
      flushSync();
      expect(chips()).toHaveLength(count);
      expect(composer().querySelector(".files .spinner")).toBeNull();
    });
  /** The user's messages, each its text and its chips. */
  const messages = () =>
    [...page().querySelectorAll(".block.user")].map((block) => ({
      text: words(block.querySelector(".bubble")) ?? "",
      files: [...block.querySelectorAll(".files li")].map(words),
    }));
  return {
    views,
    dispatch,
    flushSync,
    page,
    composer,
    box,
    control,
    send,
    chips,
    lines,
    pick,
    type,
    paste,
    uploaded,
    messages,
  };
}

describe("attaching files, on the fake", () => {
  it("takes them by its button, a drop and a paste", {
    timeout: 30_000,
  }, async () => {
    const { page, box, chips, pick, uploaded, flushSync } = await start();
    pick(file("notes.txt"));
    await uploaded(1);
    expect(chips()).toEqual(["notes.txt 5 bytes"]);

    // Files dragged over the page show where they go, until dropped.
    page().dispatchEvent(carrying("dragenter", [file("plan.pdf")]));
    flushSync();
    expect(words(page().querySelector(".drop"))).toBe(
      "Drop files to attach to your message",
    );
    const over = carrying("dragover", [file("plan.pdf")]);
    page().dispatchEvent(over);
    expect(over.defaultPrevented).toBe(true);
    const drop = carrying("drop", [file("plan.pdf")]);
    page().dispatchEvent(drop);
    flushSync();
    expect(drop.defaultPrevented).toBe(true);
    expect(page().querySelector(".drop")).toBeNull();

    // A paste of files attaches them.
    const paste = carrying("paste", [file("clip.png", { type: "image/png" })]);
    box().dispatchEvent(paste);
    expect(paste.defaultPrevented).toBe(true);
    await uploaded(3);
    expect(chips()).toEqual([
      "notes.txt 5 bytes",
      "plan.pdf 5 bytes",
      "clip.png 5 bytes",
    ]);

    // One that holds text too is a paste of the text, as Office copies it.
    const text = carrying(
      "paste",
      [file("cells.png")],
      ["Files", "text/plain"],
      "A1 B1",
    );
    box().dispatchEvent(text);
    flushSync();
    expect(boxText(box())).toBe("A1 B1");
    expect(chips()).toHaveLength(3);
  });

  it("attaches a paste that would take the text past the cap", {
    timeout: 30_000,
  }, async () => {
    const { box, chips, type, paste, uploaded } = await start();
    type("Here:");
    expect(paste("a".repeat(100_000)).defaultPrevented).toBe(true);
    await uploaded(1);
    expect(paste("a".repeat(100_000)).defaultPrevented).toBe(true);
    await uploaded(2);
    expect(chips()).toEqual([
      "Pasted text.txt 100 KB",
      "Pasted text 2.txt 100 KB",
    ]);
    expect(boxText(box())).toBe("Here:");

    // Under the cap, a paste is text.
    paste("a".repeat(99_000));
    expect(boxText(box())).toBe(`Here:${"a".repeat(99_000)}`);
    expect(chips()).toHaveLength(2);
  });

  it("keeps out a paste past the cap that it can't attach, saying why", {
    timeout: 30_000,
  }, async () => {
    const { box, chips, lines, pick, type, paste, uploaded } = await start();
    const { maxAttachmentBytes } = await import("../../wasm/lexe_bot_wasm.js");
    type("Here:");

    // Larger than a file can be.
    expect(paste("a".repeat(maxAttachmentBytes() + 1)).defaultPrevented).toBe(
      true,
    );
    await until(() =>
      expect(lines()).toEqual(["Pasted text.txt is over 33 MB."]),
    );
    expect(chips()).toEqual([]);
    expect(boxText(box())).toBe("Here:");

    // With the most files a message carries.
    pick(...Array.from({ length: 10 }, (_, i) => file(`${i + 1}.txt`)));
    await uploaded(10);
    expect(paste("a".repeat(100_000)).defaultPrevented).toBe(true);
    await until(() =>
      expect(lines()).toEqual([
        "A message can have at most 10 files, so Pasted text.txt isn't " +
          "attached.",
      ]),
    );
    expect(chips()).toHaveLength(10);
    expect(boxText(box())).toBe("Here:");
  });

  it("refuses a file over the limit and an eleventh, by name", {
    timeout: 30_000,
  }, async () => {
    const { chips, lines, pick, uploaded, control, composer, flushSync } =
      await start();
    pick(
      file("photo.png", { type: "image/png" }),
      file("video.mov", { size: 40_000_000 }),
    );
    await uploaded(1);
    expect(lines()).toEqual(["video.mov is over 33 MB."]);
    control("Remove photo.png", composer())!.click();
    flushSync();
    expect(chips()).toEqual([]);

    const eleven = Array.from({ length: 11 }, (_, i) => file(`${i + 1}.txt`));
    pick(...eleven);
    await uploaded(10);
    expect(lines()).toEqual([
      "A message can have at most 10 files, so 11.txt isn't attached.",
    ]);
  });

  it("says when the picked model can't see an image", {
    timeout: 30_000,
  }, async () => {
    const { lines, pick, uploaded, control, composer, flushSync } =
      await start();
    /** Picks the model named `name` in the composer's picker. */
    const choose = async (name: string) => {
      const trigger = [...composer().querySelectorAll("button")].find((b) =>
        b.getAttribute("aria-label")?.startsWith("Model:"),
      )!;
      trigger.click();
      flushSync();
      const row = () =>
        [
          ...document.querySelectorAll<HTMLElement>("[role=menuitemradio]"),
        ].find((r) => words(r.querySelector(".name")) === name);
      await until(() => expect(row()).toBeDefined());
      row()!.click();
      flushSync();
    };
    pick(file("photo.png", { type: "image/png" }));
    await uploaded(1);
    // The default model sees images.
    expect(lines()).toEqual([]);
    await choose("GLM 5.3");
    expect(lines()).toEqual([IMAGE_LINE]);
    await choose("DeepSeek V4.1 Flash 1214");
    expect(lines()).toEqual([]);

    // The line goes with the image.
    await choose("GLM 5.3");
    control("Remove photo.png", composer())!.click();
    flushSync();
    expect(lines()).toEqual([]);
  });

  it("names the default for a chat whose model is no longer listed", {
    timeout: 30_000,
  }, async () => {
    const shown = await start();
    const { views, dispatch, send, type, lines, pick, uploaded } = shown;
    const { composer, flushSync } = shown;
    /** The model picker's label. */
    const picker = () => {
      flushSync();
      return [...composer().querySelectorAll("button")]
        .map((b) => b.getAttribute("aria-label"))
        .find((label) => label?.startsWith("Model:"));
    };
    type("Hi");
    send().click();
    await until(() => expect(views.chat?.held).toBe(true));
    const chat = views.chat!.id;
    dispatch({ kind: "set_model", chat, model: "glm-5.3" });
    await until(() => expect(picker()).toBe("Model: GLM 5.3"));

    // Its turns run on the default, which sees images.
    dispatch({ kind: "set_model", chat, model: "deepseek-v4-1-flash" });
    await until(() => expect(picker()).toBe("Model: DeepSeek V4.1 Flash 1214"));
    pick(file("photo.png", { type: "image/png" }));
    await uploaded(1);
    expect(lines()).toEqual([]);
  });

  it("sends files with no text, which its message shows", {
    timeout: 30_000,
  }, async () => {
    const { send, pick, type, uploaded, messages, chips, box } = await start();
    expect(send().disabled).toBe(true);
    pick(file("notes.txt"));
    await uploaded(1);
    expect(send().disabled).toBe(false);

    // Enter sends as Send does.
    type("");
    box().dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await until(() =>
      expect(messages()).toEqual([{ text: "", files: ["notes.txt 5 bytes"] }]),
    );
    expect(chips()).toEqual([]);
  });

  it("shows a message's files while it is sent", {
    timeout: 30_000,
  }, async () => {
    // The message waits because the log cannot sync.
    const { views, send, pick, uploaded, page } = await start("sync_offline");
    pick(file("notes.txt"));
    await uploaded(1);
    send().click();
    await until(() => expect(views.chat?.pending).toBe(true));
    const pending = page().querySelector(".block.pending_send");
    expect([...pending!.querySelectorAll(".files li")].map(words)).toEqual([
      "notes.txt 5 bytes",
    ]);
  });

  it("keeps an edit's files, and gives them back on a rewind", {
    timeout: 30_000,
  }, async () => {
    const shown = await start();
    const { page, send, pick, type, uploaded, messages, chips, box } = shown;
    const { control, flushSync } = shown;
    pick(file("notes.txt"));
    await uploaded(1);
    // The fake answers a quick fact at once, so that the turn ends.
    type("A quick fact about these");
    send().click();
    await until(() => expect(messages()).toHaveLength(1));
    const sent = () => page().querySelector(".block.user")!;
    await until(() =>
      expect(control("Edit message", sent())?.disabled).toBe(false),
    );

    // An edit starts with the message's files, and sends them again.
    control("Edit message", sent())!.click();
    flushSync();
    const edit = sent().querySelector<HTMLTextAreaElement>(".edit textarea")!;
    expect([...sent().querySelectorAll(".files li")].map(words)).toEqual([
      "notes.txt 5 bytes",
    ]);
    edit.value = "A quick fact about the first";
    edit.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    control("Send", sent())!.click();
    await until(() =>
      expect(messages()).toEqual([
        { text: "A quick fact about the first", files: ["notes.txt 5 bytes"] },
      ]),
    );
    await until(() =>
      expect(control("More for this message", sent())?.disabled).toBe(false),
    );

    // A rewind, from the message's menu, puts the text and the files back,
    // uploaded.
    control("More for this message", sent())!.click();
    flushSync();
    control("Go back to before this message", sent())!.click();
    await until(() =>
      expect(boxText(box())).toBe("A quick fact about the first"),
    );
    expect(chips()).toEqual(["notes.txt 5 bytes"]);
    expect(send().disabled).toBe(false);
  });

  it("keeps each chat's text and files", { timeout: 30_000 }, async () => {
    const { views, dispatch, pick, type, uploaded, chips, box } = await start();
    await until(() => expect(views.chats.length).toBeGreaterThan(0));
    pick(file("notes.txt"));
    type("For a new chat");
    await uploaded(1);

    const other = views.chats[0].id;
    dispatch({ kind: "open_chat", chat: other });
    await until(() => expect(views.chat?.id).toBe(other));
    await until(() => expect(chips()).toEqual([]));
    expect(boxText(box())).toBe("");
    type("For this one");

    dispatch({ kind: "open_chat", chat: null });
    await until(() => expect(views.chat).toBeNull());
    await until(() => expect(chips()).toEqual(["notes.txt 5 bytes"]));
    expect(boxText(box())).toBe("For a new chat");

    dispatch({ kind: "open_chat", chat: other });
    await until(() => expect(boxText(box())).toBe("For this one"));
  });
});
