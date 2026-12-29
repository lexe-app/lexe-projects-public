// @vitest-environment happy-dom
import { type ComponentProps, flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ErrorView,
  FileSaveState,
  FileState,
  FileView,
  HomeView,
  Intent,
} from "../../wasm/lexe_bot_wasm.js";
import { device } from "../lib/device.svelte";
import { render } from "../test/mount.svelte";
import { edits } from "./edit.svelte";
import OpenFile from "./OpenFile.svelte";

const { client, dispatch, taken, toast } = vi.hoisted(() => ({
  client: { writeFile: vi.fn(), cancelUpload: vi.fn() },
  dispatch:
    vi.fn<(intent: Intent, refused: (error: ErrorView) => void) => void>(),
  taken: vi.fn(),
  toast: vi.fn(),
}));
vi.mock("../lib/views.svelte", async (actual) => ({
  ...(await actual<object>()),
  connected: async () => client,
  dispatch,
  taken,
}));
vi.mock("../ui/toast.svelte", () => ({ toast }));

beforeEach(() => {
  vi.resetAllMocks();
  document.body.replaceChildren();
  device.setWordWrap(false);
});

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 5 });

const home: HomeView = {
  id: "h",
  name: "Cloud",
  kind: "cloud",
  state: { kind: "online", computer: "ready" },
  selected: true,
  disk: null,
  deletion: null,
  sandbox: null,
  update: null,
  files_gone_before: null,
  connections: [],
  connectors: [],
  connect: { can: null, flow: null, listed: null },
  new_chat: { kind: "plain", suggestions: [] },
  files: {
    folder: null,
    file: null,
    changes_files: true,
    has_trash: false,
    trash: null,
  },
  memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
  level: null,
  enclave: null,
};

/** A text's state, of `size` bytes if not as many as it has. */
const textState = (
  text: string,
  size = new TextEncoder().encode(text).length,
): FileState => ({ kind: "text", size, text, markdown: null });

/** A text file that may be edited, anew each time, with `change`. */
const file = (text: string, change: Partial<FileView> = {}): FileView => ({
  path: "/home/notes/a.txt",
  asked_path: "notes/a.txt",
  name: "a.txt",
  state: textState(text),
  copy: null,
  newer: null,
  version: "v1",
  editable: true,
  save: null,
  ...change,
});

/** The open file `shown`, and what a person does with it. */
function open(shown: FileView) {
  const onretry = vi.fn();
  const onsaved = vi.fn();
  let exported: ReturnType<typeof OpenFile> | undefined;
  /** The component, whose `stop` the test then has. */
  const Opened = (...args: Parameters<typeof OpenFile>) => {
    exported = OpenFile(...args);
    return exported;
  };
  const props: ComponentProps<typeof OpenFile> = {
    home,
    name: "a.txt",
    file: shown,
    onretry,
    onsaved,
  };
  const page = render(Opened, props);
  const stop = () => {
    exported!.stop();
    flushSync();
  };
  const box = () => page.target.querySelector("pre")!;
  /** The Word wrap button, where the file's text shows as text. */
  const wrap = () =>
    page.target.querySelector<HTMLButtonElement>("button[aria-pressed]");
  /** The buttons that show, but for Word wrap. */
  const showing = () =>
    [...page.target.querySelectorAll("button")].filter(
      (b) => !b.closest(".actions.away") && b !== wrap(),
    );
  /** Their words; of Save's, the one that shows. */
  const buttons = () =>
    showing().map((b) =>
      (b.querySelector(".word:not(.away)") ?? b).textContent.trim(),
    );
  /** The button that shows as `name`. */
  const button = (name: string) => {
    const found = showing()[buttons().indexOf(name)];
    if (!found) throw new Error(`No ${name}: ${buttons()}`);
    return found;
  };
  const press = (name: string) => {
    button(name).click();
    flushSync();
  };
  const type = (text: string) => {
    box().textContent = text;
    box().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  /**
   * Makes the box's text `text` in its own text node, with no `beforeinput`,
   * as an input method's text comes.
   */
  const compose = (text: string) => {
    (box().firstChild as Text).data = text;
    box().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  /** Presses Edit, then types `text`. */
  const editTo = async (text: string) => {
    press("Edit");
    await until(() => expect(document.activeElement).toBe(box()));
    type(text);
  };
  /** Presses Save, and waits until what that brought at once is read. */
  const save = async () => {
    const before = taken.mock.calls.length;
    press("Save");
    await until(() => expect(taken).toHaveBeenCalledTimes(before + 1));
    flushSync();
  };
  /** The core's next word on the save. */
  const saving = (state: FileSaveState | null, change = {}) =>
    page.set({ file: { ...shown, save: state, ...change } });
  return {
    ...page,
    onretry,
    onsaved,
    stop,
    box,
    buttons,
    button,
    press,
    type,
    compose,
    editTo,
    save,
    saving,
    wrap,
  };
}

const dialogs = () => [...document.querySelectorAll("dialog")];
/** Answers the one dialog open with its button `name`, once it has closed. */
async function answer(name: string) {
  expect(dialogs()).toHaveLength(1);
  const buttons = [...dialogs()[0].querySelectorAll("button")];
  buttons.find((b) => b.textContent.trim() === name)!.click();
  await until(() => expect(dialogs()).toHaveLength(0));
  flushSync();
}

/** A field outside the file, with the focus. */
function fieldElsewhere(): HTMLInputElement {
  const field = document.body.appendChild(document.createElement("input"));
  field.focus();
  expect(document.activeElement).toBe(field);
  return field;
}

/** Leaves the focus on nothing, as a browser does from a disabled button. */
function dropFocus() {
  // happy-dom leaves it on a disabled button, so it goes by way of a field.
  const field = fieldElsewhere();
  field.blur();
  field.remove();
  expect(document.activeElement).toBe(document.body);
}

/** Presses a key at `target`; gives whether the page took it. */
function key(target: EventTarget, init: KeyboardEventInit): boolean {
  const e = new KeyboardEvent("keydown", {
    bubbles: true,
    cancelable: true,
    ...init,
  });
  target.dispatchEvent(e);
  flushSync();
  return e.defaultPrevented;
}

const heading = () => dialogs()[0]?.querySelector("h2")?.textContent;

/** Has the home take each piece written, whole. */
function takeWrites() {
  client.writeFile.mockImplementation(
    async (_home, _path, _upload, offset: number, data: Uint8Array) => ({
      upload: "u",
      taken: offset + data.length,
    }),
  );
}

/** What the last write that replaces the file wrote. */
function written(): string {
  const data = client.writeFile.mock.lastCall![4] as Uint8Array;
  return new TextDecoder("utf-8", { ignoreBOM: true }).decode(data);
}

const WAITING: FileSaveState = { kind: "saving", waking: false };
const CHANGED: FileSaveState = { kind: "changed" };
const FAILED: FileSaveState = { kind: "failed", why: "Work is offline." };

describe("Edit", () => {
  it("is offered for text of at most 512 KiB", () => {
    const sized = (size: number) =>
      open(file("a", { state: textState("a", size) })).buttons();
    expect(sized(524_288)).toEqual(["Edit", "Download"]);
    expect(sized(524_289)).toEqual(["Download"]);
  });

  it("isn't offered where the core says no, or with no version", () => {
    expect(open(file("a", { editable: false })).buttons()).toEqual([
      "Download",
    ]);
    expect(open(file("a", { version: null })).buttons()).toEqual(["Download"]);
  });

  it("isn't offered for an SVG, which shows as a picture", () => {
    const svg = open(file("<svg/>", { name: "a.svg" }));
    expect(svg.target.querySelector("img")).not.toBeNull();
    expect(svg.buttons()).toEqual(["Download"]);
  });

  it("shows the source in a rendered file's place", async () => {
    const state: FileState = {
      kind: "text",
      size: 4,
      text: "a\r\n",
      markdown: [],
    };
    const page = open(file("", { name: "a.md", state }));
    expect(page.box()).toBeNull();
    page.press("Edit");
    expect(page.box().textContent).toBe("a\n");
    page.press("Cancel");
    await until(() => expect(page.box()).toBeNull());
  });

  it("keeps the text's element, and Cancel puts the text back", async () => {
    const page = open(file("one\n"));
    const box = page.box();
    await page.editTo("one\ntwo\n");
    expect(page.buttons()).toEqual(["Cancel", "Save"]);
    expect(edits).toMatchObject({ name: "a.txt", unsaved: true });
    expect(edits.home?.id).toBe("h");

    page.press("Cancel");
    await answer("Keep editing");
    expect(box.textContent).toBe("one\ntwo\n");
    page.press("Cancel");
    await answer("Discard");
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    expect(page.box()).toBe(box);
    expect(box.textContent).toBe("one\n");
    expect(edits).toMatchObject({ home: null, unsaved: false });
  });
});

describe("the head's buttons", () => {
  it("take no second press of a double click, as it would move the focus", async () => {
    const page = open(file("one"));
    /** Whether a press on `name`, the `detail`th of a click, does nothing. */
    const dropped = (name: string, detail: number) =>
      !page.button(name).dispatchEvent(
        new MouseEvent("mousedown", {
          bubbles: true,
          cancelable: true,
          detail,
        }),
      );
    for (const name of ["Edit", "Download"]) {
      expect(dropped(name, 1), name).toBe(false);
      expect(dropped(name, 2), name).toBe(true);
    }
    await page.editTo("two");
    for (const name of ["Cancel", "Save"]) {
      expect(dropped(name, 1), name).toBe(false);
      expect(dropped(name, 2), name).toBe(true);
    }
  });
});

describe("a save", () => {
  it("sends the box's text, mended, and the version at Edit", async () => {
    const page = open(file("one\r\ntwo\r\n"));
    // The file's last line end shows no line, so it stays the file's.
    await page.editTo("one\ntwo\nthree");
    page.press("Save");
    expect(dispatch).toHaveBeenCalledExactlyOnceWith(
      {
        kind: "save_file",
        home: "h",
        path: "/home/notes/a.txt",
        text: "one\ntwo\nthree\n",
        base: "v1",
      },
      expect.any(Function),
    );
  });

  it("sends the text without the byte-order mark it began with", async () => {
    const page = open(file("\ufeffone\n"));
    expect(page.box().textContent).toBe("one\n");
    await page.editTo("one\n");
    expect(page.button("Save").disabled).toBe(true);
    page.type("two\n");
    page.press("Save");
    expect(dispatch.mock.lastCall![0]).toMatchObject({ text: "two\n" });
  });

  it("has nothing to send while the text is as it was", async () => {
    const page = open(file("one\n"));
    await page.editTo("one");
    expect(page.button("Save").disabled).toBe(true);
  });

  it("takes no change, nor Cancel or Escape, while under way", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    const typing = () => {
      const e = new Event("beforeinput", { bubbles: true, cancelable: true });
      page.box().dispatchEvent(e);
      return e.defaultPrevented;
    };
    expect(typing()).toBe(false);

    dispatch.mockImplementation(() => page.saving(WAITING));
    await page.save();
    expect(page.buttons()).toEqual(["Cancel", "Saving"]);
    expect(page.button("Cancel").disabled).toBe(true);
    expect(page.button("Saving").disabled).toBe(true);
    expect(edits.saving).toBe(true);
    expect(typing()).toBe(true);
    key(page.box(), { key: "Escape" });
    key(page.box(), { key: "s", metaKey: true });
    expect(dialogs()).toEqual([]);
    expect(dispatch).toHaveBeenCalledOnce();

    page.saving({ kind: "saving", waking: true });
    expect(page.buttons()).toEqual(["Cancel", "Waking"]);
    page.saving(WAITING);
    expect(page.buttons()).toEqual(["Cancel", "Saving"]);
  });

  it("ends the edit as it lands, with no read", async () => {
    const page = open(file("one"));
    const box = page.box();
    await page.editTo("two");
    dispatch.mockImplementation(() => page.saving(WAITING));
    await page.save();
    page.set({ file: file("two", { version: "v2" }) });
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    expect(page.box()).toBe(box);
    expect(box.textContent).toBe("two");
    expect(box.hasAttribute("contenteditable")).toBe(false);
    expect(page.onretry).not.toHaveBeenCalled();
    expect(edits).toMatchObject({ home: null, unsaved: false, saving: false });
  });

  it("keeps the edit if its file goes from view", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    dispatch.mockImplementation(() => page.saving(WAITING));
    await page.save();
    page.set({ file: null });
    expect(page.buttons()).toEqual(["Cancel", "Save"]);
    expect(page.box().textContent).toBe("two");
    expect(edits.unsaved).toBe(true);
  });

  it("says why it failed, each time, with no update to tell", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    dispatch.mockImplementationOnce(() => page.saving(FAILED));
    await page.save();
    const said = { message: "Work is offline.", tone: "error" };
    expect(toast.mock.calls).toEqual([[said]]);
    page.saving({ ...FAILED });
    expect(toast).toHaveBeenCalledOnce();
    expect(page.button("Save").disabled).toBe(false);
    expect(page.box().textContent).toBe("two");

    // The home's view is as it was, so the core sends no update.
    await page.save();
    expect(dispatch).toHaveBeenCalledTimes(2);
    expect(toast.mock.calls).toEqual([[said], [said]]);
    expect(page.button("Save").disabled).toBe(false);
  });

  it("says why the core refused it", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    const message = "This file is still being saved";
    dispatch.mockImplementation((_, refused) =>
      queueMicrotask(() => refused({ kind: "other", message })),
    );
    await page.save();
    expect(toast.mock.calls).toEqual([[{ message, tone: "error" }]]);
    expect(page.button("Save").disabled).toBe(false);
    expect(page.box().textContent).toBe("two");
  });
});

describe("the focus, after a save that fails", () => {
  /** Saves an edit of "two", its "w" selected, by a click on Save. */
  async function saved() {
    const page = open(file("one"));
    await page.editTo("two");
    const text = page.box().firstChild!;
    getSelection()?.setBaseAndExtent(text, 1, text, 2);
    document.dispatchEvent(new Event("selectionchange"));
    dispatch.mockImplementation(() => page.saving(WAITING));
    page.button("Save").focus();
    expect(document.activeElement).not.toBe(page.box());
    await page.save();
    return page;
  }

  it("goes back to the text, and to what was selected in it", async () => {
    const page = await saved();
    getSelection()?.removeAllRanges();
    page.saving(FAILED);
    expect(document.activeElement).toBe(page.box());
    expect(getSelection()?.toString()).toBe("w");
  });

  it("goes back from the page, where a browser drops it", async () => {
    const page = await saved();
    dropFocus();
    page.saving(FAILED);
    expect(document.activeElement).toBe(page.box());
  });

  it("goes back once a write that replaces the file throws", async () => {
    const page = await saved();
    page.saving(CHANGED);
    const { promise, reject } = Promise.withResolvers();
    client.writeFile.mockReturnValue(promise);
    await answer("Replace file");
    await until(() => expect(client.writeFile).toHaveBeenCalledOnce());
    page.box().blur();
    expect(document.activeElement).toBe(document.body);
    reject({ kind: "network", message: "Broke." });
    await until(() => expect(toast).toHaveBeenCalledOnce());
    expect(document.activeElement).toBe(page.box());
  });

  it("stays in a field where the user has put it since", async () => {
    const page = await saved();
    const field = fieldElsewhere();
    page.saving(FAILED);
    expect(toast).toHaveBeenCalledOnce();
    expect(document.activeElement).toBe(field);
  });
});

describe("a save of a file that changed", () => {
  /** An edit whose save found the file changed. */
  async function changed(was = "one", now = "two") {
    const page = open(file(was));
    await page.editTo(now);
    dispatch.mockImplementation(() => page.saving(CHANGED));
    await page.save();
    return page;
  }

  it("asks once for each save", async () => {
    const page = await changed();
    expect(heading()).toBe("a.txt changed since you opened it");
    page.saving({ ...CHANGED });
    expect(dialogs()).toHaveLength(1);
    await answer("Keep editing");
    expect(page.box().textContent).toBe("two");
    page.saving({ ...CHANGED });
    expect(dialogs()).toEqual([]);

    dispatch.mockImplementation(() => page.saving(WAITING));
    await page.save();
    expect(dialogs()).toEqual([]);
    page.saving(CHANGED);
    expect(dialogs()).toHaveLength(1);
  });

  it("discards the changes, and reads the file", async () => {
    const page = await changed();
    await answer("Discard changes");
    await until(() => expect(page.onretry).toHaveBeenCalledOnce());
    flushSync();
    expect(page.buttons()).toEqual(["Edit", "Download"]);
    expect(client.writeFile).not.toHaveBeenCalled();
  });

  it("replaces the file, then reads it", async () => {
    takeWrites();
    const page = await changed("\ufeffone\r\n", "one\ntwo");
    const typed = page.box().firstChild;
    await answer("Replace file");
    await until(() => expect(page.onretry).toHaveBeenCalledOnce());
    flushSync();
    expect(client.writeFile).toHaveBeenCalledExactlyOnceWith(
      "h",
      "/home/notes/a.txt",
      null,
      0,
      expect.any(Uint8Array),
      true,
      true,
    );
    expect(written()).toBe("\ufeffone\r\ntwo\r\n");

    // The box stays as it was typed in, still saving until the file is read
    // again, and after, as it shows the file's lines already.
    expect(page.buttons()).toEqual(["Cancel", "Saving"]);
    page.set({ file: file("", { state: { kind: "loading" }, version: null }) });
    expect(page.buttons()).toEqual(["Cancel", "Saving"]);
    expect(page.box().firstChild).toBe(typed);
    expect(page.box().textContent).toBe("one\ntwo");
    page.set({ file: file("one\r\ntwo\r\n", { version: "v3" }) });
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    expect(page.box().firstChild).toBe(typed);
    expect(page.box().textContent).toBe("one\ntwo");
  });

  it("ends the edit so too, where it gave the text a last line end", async () => {
    takeWrites();
    // What a box of "one" holds after Enter at its end: the line end, and one
    // that gives the empty last line its height.
    const page = await changed("one", "one\n\n");
    await answer("Replace file");
    await until(() => expect(page.onretry).toHaveBeenCalledOnce());
    flushSync();
    expect(written()).toBe("one\n");

    page.set({ file: loading() });
    page.set({ file: file("one\n", { version: "v3" }) });
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
  });

  it("goes on with the edit if the write fails", async () => {
    const message = "The connection to this computer broke. Try again.";
    client.writeFile.mockRejectedValue({ kind: "network", message });
    const page = await changed();
    await answer("Replace file");
    await until(() =>
      expect(toast.mock.calls).toEqual([[{ message, tone: "error" }]]),
    );
    flushSync();
    expect(page.button("Save").disabled).toBe(false);
    expect(page.box().textContent).toBe("two");
    expect(page.onretry).not.toHaveBeenCalled();
  });

  /** What the page may know of a change before the save finds it. */
  const known: [string, Partial<FileView>][] = [
    ["newer", { newer: "changed" }],
    ["at another version", { version: "v2" }],
  ];

  it.each(known)(
    "asks only as the save ends, where the file is known to be %s",
    async (_, change) => {
      const page = open(file("one"));
      await page.editTo("two");
      page.set({ file: file("one", change) });
      dispatch.mockImplementation(() => page.saving(WAITING, change));
      await page.save();
      expect(dialogs()).toEqual([]);
      expect(dispatch).toHaveBeenCalledExactlyOnceWith(
        {
          kind: "save_file",
          home: "h",
          path: "/home/notes/a.txt",
          text: "two",
          base: "v1",
        },
        expect.any(Function),
      );
      expect(page.buttons()).toEqual(["Cancel", "Saving"]);

      page.saving(CHANGED, change);
      expect(heading()).toBe("a.txt changed since you opened it");
      expect(page.button("Save").disabled).toBe(false);
    },
  );

  it("asks nothing if the save lands on a file known to be newer", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    const newer = { newer: "changed" as const };
    page.set({ file: file("one", newer) });
    dispatch.mockImplementation(() => page.saving(WAITING, newer));
    await page.save();
    page.set({ file: file("two", { version: "v2" }) });
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    expect(dialogs()).toEqual([]);
    expect(edits.home).toBeNull();
  });

  it.each<[string, FileView["newer"], FileView["newer"], string]>([
    ["went while it saved", null, "gone", "a.txt no longer exists"],
    ["is back", "gone", null, "a.txt changed since you opened it"],
  ])(
    "says what the file is as the save ends, if it %s",
    async (_, before, after, title) => {
      const page = open(file("one"));
      await page.editTo("two");
      page.set({ file: file("one", { newer: before }) });
      dispatch.mockImplementation(() =>
        page.saving(WAITING, { newer: before }),
      );
      await page.save();
      expect(dialogs()).toEqual([]);
      page.saving(CHANGED, { newer: after });
      expect(heading()).toBe(title);
    },
  );

  it("offers to save one that is gone as a new file", async () => {
    takeWrites();
    const page = open(file("one"));
    await page.editTo("two");
    const gone = { newer: "gone" as const };
    page.set({ file: file("one", gone) });
    dispatch.mockImplementation(() => page.saving(CHANGED, gone));
    await page.save();
    expect(dispatch).toHaveBeenCalledOnce();
    const [dialog] = dialogs();
    expect(heading()).toBe("a.txt no longer exists");
    expect(
      dialog.querySelector("p")?.textContent.replace(/\s+/g, " ").trim(),
    ).toBe(
      "Your changes aren't saved yet. Save your text as a new file, or " +
        "discard your changes.",
    );
    const buttons = [...dialog.querySelectorAll("button")];
    expect(buttons.map((b) => b.textContent.trim())).toEqual([
      "Keep editing",
      "Discard changes",
      "Save as new file",
    ]);
    // Neither quiet nor as a danger: the app's primary button.
    expect(buttons[2].matches(".ghost, .secondary, .danger")).toBe(false);
    await answer("Save as new file");
    await until(() => expect(page.onretry).toHaveBeenCalledOnce());
    expect(written()).toBe("two");
  });
});

/** An edit of "one" to "two" whose save found the file `newer`. */
async function foundChanged(newer: FileView["newer"] = "changed") {
  const page = open(file("one"));
  await page.editTo("two");
  dispatch.mockImplementation(() => page.saving(CHANGED, { newer }));
  await page.save();
  expect(dialogs()).toHaveLength(1);
  return page;
}

/** That edit, with its text written over the file, which isn't read yet. */
async function replaced() {
  takeWrites();
  const page = await foundChanged();
  await answer("Replace file");
  await until(() => expect(page.onretry).toHaveBeenCalledOnce());
  flushSync();
  expect(page.buttons()).toEqual(["Cancel", "Saving"]);
  return page;
}

const loading = () => file("", { state: { kind: "loading" }, version: null });

describe("text that comes into the box while it saves", () => {
  /** Expects that the edit goes on from "two" at `base`, and saves all. */
  async function goesOn(
    page: ReturnType<typeof open>,
    node: Node,
    base: string,
  ) {
    expect(page.buttons()).toEqual(["Cancel", "Save"]);
    expect(page.button("Save").disabled).toBe(false);
    expect(edits).toMatchObject({ unsaved: true, saving: false });
    expect(page.box().firstChild).toBe(node);
    expect(page.box().childNodes).toHaveLength(1);
    expect(page.box().textContent).toBe("two and more");
    expect(page.box().getAttribute("aria-readonly")).not.toBe("true");

    dispatch.mockReset();
    await page.save();
    expect(dispatch).toHaveBeenCalledOnce();
    expect(dispatch.mock.lastCall![0]).toMatchObject({
      text: "two and more",
      base,
    });
  }

  it("is yet to save once the save lands", async () => {
    const page = open(file("one more"));
    await page.editTo("two");
    const box = page.box();
    const node = box.firstChild!;
    dispatch.mockImplementation(() => page.saving(WAITING));
    await page.save();
    page.compose("two and more");
    expect(page.text()).toContain("8 bytes");

    page.set({ file: file("two", { version: "v2" }) });
    expect(page.box()).toBe(box);
    expect(page.text()).toContain("3 bytes");
    await goesOn(page, node, "v2");
  });

  it("is read as before, once the save gave the file a last line end", async () => {
    const page = open(file("one"));
    // What a box holds after Enter at its text's end: the line end, and one
    // that gives the empty last line its height.
    await page.editTo("two\n\n");
    dispatch.mockImplementation(() => page.saving(WAITING));
    await page.save();
    page.compose("two\nthree");
    page.set({ file: file("two\n", { version: "v2" }) });
    expect(edits.unsaved).toBe(true);

    page.type("two\n\n");
    expect(edits.unsaved).toBe(false);
    page.type("two\nthree");
    dispatch.mockReset();
    await page.save();
    expect(dispatch.mock.lastCall![0]).toMatchObject({
      text: "two\nthree",
      base: "v2",
    });
  });

  /**
   * An edit whose "two" was written over the file by the dialog's button
   * `name`, with more text come meanwhile, and the file not yet read again.
   */
  async function writtenOver(name: string, newer: FileView["newer"]) {
    const page = await foundChanged(newer);
    const node = page.box().firstChild!;
    const { promise, resolve } = Promise.withResolvers();
    client.writeFile.mockReturnValue(promise);
    await answer(name);
    await until(() => expect(client.writeFile).toHaveBeenCalledOnce());
    page.compose("two and more");
    resolve({ upload: "u", taken: 3 });
    await until(() => expect(page.onretry).toHaveBeenCalledOnce());
    flushSync();
    expect(written()).toBe("two");
    expect(page.buttons()).toEqual(["Cancel", "Saving"]);
    // So that leaving the page before then asks about it.
    expect(edits.unsaved).toBe(true);
    return { page, node };
  }

  it.each([
    ["Replace file", "changed" as const],
    ["Save as new file", "gone" as const],
  ])("is yet to save after %s, once the file is read", async (name, newer) => {
    const { page, node } = await writtenOver(name, newer);
    const box = page.box();
    page.set({ file: loading() });
    page.set({ file: file("two", { version: "v3" }) });
    expect(page.box()).toBe(box);
    expect(page.text()).toContain("3 bytes");
    await goesOn(page, node, "v3");
  });

  const offline: HomeView = { ...home, state: { kind: "offline" } };
  const failed: FileState = { kind: "failed", why: "Work is offline." };
  it.each<[string, Partial<{ home: HomeView; file: FileView | null }>[]]>([
    ["the home goes offline before the read", [{ home: offline }]],
    [
      "the home goes offline during the read",
      [{ file: loading() }, { home: offline }],
    ],
    ["the file goes from view", [{ file: null }]],
    [
      "the read fails",
      [
        { file: loading() },
        { file: file("", { state: failed, version: null }) },
      ],
    ],
  ])("is yet to save over what was written, if %s", async (_, changes) => {
    const { page, node } = await writtenOver("Replace file", "changed");
    const box = page.box();
    // The page may yet show the file as it was before the write.
    page.set({ file: file("theirs", { version: "v2" }) });
    expect(page.buttons()).toEqual(["Cancel", "Saving"]);
    for (const change of changes) page.set(change);
    expect(page.box()).toBe(box);
    // The size and the version are of the edit, not of the file in view.
    expect(page.text()).toContain("3 bytes");
    await goesOn(page, node, "v1");
  });
});

describe("the box, to a screen reader", () => {
  const readonly = (page: ReturnType<typeof open>) =>
    page.box().getAttribute("aria-readonly") === "true";

  it("is read-only while a save is under way", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    expect(readonly(page)).toBe(false);
    dispatch.mockImplementation(() => page.saving(WAITING));
    await page.save();
    expect(readonly(page)).toBe(true);
    page.saving(FAILED);
    expect(readonly(page)).toBe(false);
  });

  it("is read-only until a file that was replaced is read", async () => {
    const page = await replaced();
    expect(readonly(page)).toBe(true);
    page.set({ file: loading() });
    expect(readonly(page)).toBe(true);
    page.set({ file: file("two", { version: "v3" }) });
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    expect(readonly(page)).toBe(false);
  });
});

describe("the page hears of an edit that was written", () => {
  it("once, as a save lands", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    dispatch.mockImplementation(() => page.saving(WAITING));
    await page.save();
    expect(page.onsaved).not.toHaveBeenCalled();
    page.set({ file: file("two", { version: "v2" }) });
    expect(page.onsaved).toHaveBeenCalledOnce();
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    page.set({ file: file("two", { version: "v2" }) });
    expect(page.onsaved).toHaveBeenCalledOnce();
  });

  it.each([
    ["Replace file", "changed" as const],
    ["Save as new file", "gone" as const],
  ])("once, as the write of %s is done", async (name, newer) => {
    const page = await foundChanged(newer);
    const { promise, resolve } = Promise.withResolvers();
    client.writeFile.mockReturnValue(promise);
    await answer(name);
    await until(() => expect(client.writeFile).toHaveBeenCalledOnce());
    expect(page.onsaved).not.toHaveBeenCalled();
    resolve({ upload: "u", taken: 3 });
    await until(() => expect(page.onsaved).toHaveBeenCalledOnce());
    page.set({ file: loading() });
    page.set({ file: file("two", { version: "v3" }) });
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    expect(page.onsaved).toHaveBeenCalledOnce();
  });

  it("not of a save that fails", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    dispatch.mockImplementation(() => page.saving(FAILED));
    await page.save();
    expect(toast).toHaveBeenCalledOnce();
    expect(page.onsaved).not.toHaveBeenCalled();
  });

  it("not of a save that is refused", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    dispatch.mockImplementation((_, refused) =>
      refused({ kind: "other", message: "No." }),
    );
    await page.save();
    expect(toast).toHaveBeenCalledOnce();
    expect(page.onsaved).not.toHaveBeenCalled();
  });

  it("not of a save that finds the file changed", async () => {
    const page = await foundChanged();
    await answer("Keep editing");
    expect(page.onsaved).not.toHaveBeenCalled();
  });

  it("not of a write over the file that fails", async () => {
    client.writeFile.mockRejectedValue({ kind: "network", message: "Broke." });
    const page = await foundChanged();
    await answer("Replace file");
    await until(() => expect(toast).toHaveBeenCalledOnce());
    expect(page.onsaved).not.toHaveBeenCalled();
  });
});

describe("the question about a file that changed", () => {
  it.each([
    ["is stopped", "stop" as const],
    ["leaves the page", "leave" as const],
  ])("goes with its edit, as that %s", async (_, end) => {
    const page = await foundChanged();
    const focus = vi.spyOn(HTMLElement.prototype, "focus");
    const scroll = vi.spyOn(Element.prototype, "scrollTo");
    page[end]();
    expect(dialogs()).toEqual([]);
    // All that an answer would have set off.
    await new Promise((resolve) => setTimeout(resolve));
    expect(focus).not.toHaveBeenCalled();
    expect(scroll).not.toHaveBeenCalled();
    focus.mockRestore();
    scroll.mockRestore();
    expect(client.writeFile).not.toHaveBeenCalled();
    expect(page.onretry).not.toHaveBeenCalled();
    expect(edits).toMatchObject({ home: null, unsaved: false });
  });

  it("closes on Back, and the edit goes on where it was", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    const text = page.box().firstChild!;
    getSelection()?.setBaseAndExtent(text, 1, text, 2);
    document.dispatchEvent(new Event("selectionchange"));
    dispatch.mockImplementation(() => page.saving(CHANGED));
    await page.save();
    expect(dialogs()).toHaveLength(1);
    expect(document.activeElement).not.toBe(page.box());
    getSelection()?.removeAllRanges();

    window.dispatchEvent(new Event("popstate"));
    await until(() => expect(document.activeElement).toBe(page.box()));
    expect(dialogs()).toEqual([]);
    expect(getSelection()?.toString()).toBe("w");
    expect(page.buttons()).toEqual(["Cancel", "Save"]);
    expect(page.box().textContent).toBe("two");
    expect(client.writeFile).not.toHaveBeenCalled();
    expect(page.onretry).not.toHaveBeenCalled();
  });
});

describe("the focus, after a save that lands", () => {
  /** Has a save land, with the focus where `put` puts it meanwhile. */
  async function landing(put: (page: ReturnType<typeof open>) => void) {
    const page = open(file("one"));
    await page.editTo("two");
    dispatch.mockImplementation(() => page.saving(WAITING));
    page.button("Save").focus();
    await page.save();
    put(page);
    // Edit gets the focus a tick after the edit has ended.
    page.set({ file: file("two", { version: "v2" }) });
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    await new Promise((resolve) => setTimeout(resolve));
    return page;
  }

  it.each<[string, (page: ReturnType<typeof open>) => void]>([
    [
      "Save",
      (page) => expect(document.activeElement).toBe(page.button("Saving")),
    ],
    ["the text", (page) => page.box().focus()],
    ["nothing", dropFocus],
  ])("goes to Edit from %s", async (_, put) => {
    const page = await landing(put);
    expect(document.activeElement).toBe(page.button("Edit"));
  });

  it("stays in a field outside the file", async () => {
    let field: HTMLElement | undefined;
    await landing(() => {
      field = fieldElsewhere();
    });
    expect(document.activeElement).toBe(field);
  });

  it("stays in a dialog that is open", async () => {
    const dialog = document.createElement("dialog");
    const button = dialog.appendChild(document.createElement("button"));
    await landing(() => {
      document.body.append(dialog);
      dialog.showModal();
      button.focus();
    });
    expect(document.activeElement).toBe(button);
  });
});

describe("Escape", () => {
  const places: [string, (page: ReturnType<typeof open>) => HTMLElement][] = [
    ["in the text", (page) => page.box()],
    ["on Cancel", (page) => page.button("Cancel")],
    ["on nothing", () => document.body],
  ];

  it.each(places)("ends an edit with no changes, %s", async (_, at) => {
    const page = open(file("one"));
    await page.editTo("one");
    expect(key(at(page), { key: "Escape" })).toBe(true);
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    expect(dialogs()).toEqual([]);
  });

  it.each(places)("asks about changes, %s", async (_, at) => {
    const page = open(file("one"));
    await page.editTo("two");
    key(at(page), { key: "Escape" });
    expect(heading()).toBe("Discard changes?");
    await answer("Discard");
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    expect(page.box().textContent).toBe("one");
  });

  it("isn't the edit's in a field outside the file, but Save's keys are", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    const field = fieldElsewhere();
    expect(key(field, { key: "Escape" })).toBe(false);
    expect(dialogs()).toEqual([]);
    expect(page.buttons()).toEqual(["Cancel", "Save"]);

    dispatch.mockImplementation(() => page.saving(FAILED));
    for (const [n, held] of [{ metaKey: true }, { ctrlKey: true }].entries()) {
      expect(key(field, { key: "s", ...held })).toBe(true);
      expect(dispatch).toHaveBeenCalledTimes(n + 1);
      await until(() => expect(toast).toHaveBeenCalledTimes(n + 1));
    }
  });

  it("isn't the edit's once something else took it", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    page.box().addEventListener("keydown", (e) => e.preventDefault());
    key(page.box(), { key: "Escape" });
    expect(dialogs()).toEqual([]);
    expect(page.buttons()).toEqual(["Cancel", "Save"]);
  });
});

describe("an edit whose text replaced the file", () => {
  it.each<[string, Partial<{ home: HomeView; file: FileView | null }>]>([
    ["the home falls asleep", { home: { ...home, state: { kind: "asleep" } } }],
    [
      "the home goes offline",
      { home: { ...home, state: { kind: "offline" } } },
    ],
    ["the file goes from view", { file: null }],
  ])("ends if %s before the file is read", async (_, change) => {
    const page = await replaced();
    page.set({ file: loading() });
    expect(edits.home).not.toBeNull();
    page.set(change);
    await until(() => expect(edits.home).toBeNull());
    flushSync();
    expect(page.target.querySelector("[contenteditable]")).toBeNull();
    expect(page.buttons()).not.toContain("Saving");
  });

  it("ends if the read fails", async () => {
    const page = await replaced();
    page.set({ file: loading() });
    const state: FileState = { kind: "failed", why: "Work is offline." };
    page.set({ file: file("", { state, version: null }) });
    await until(() => expect(edits.home).toBeNull());
    flushSync();
    expect(page.text()).toContain("Work is offline.");
    expect(page.buttons()).toEqual(["Try again"]);
  });
});

describe("an edit", () => {
  /** An edit of two lines, each in a text node, the caret after the first. */
  async function parted() {
    const page = open(file("one\ntwo"));
    await page.editTo("one\ntwo");
    const one = page.box().firstChild as Text;
    const two = one.splitText(4);
    getSelection()!.collapse(one, 4);
    const caret = () => [
      getSelection()!.focusNode,
      getSelection()!.focusOffset,
    ];
    return { page, one, two, caret };
  }

  it("at an input, puts a caret after a line end at the next node's start", async () => {
    const { page, two, caret } = await parted();
    page.box().dispatchEvent(new InputEvent("input", { bubbles: true }));
    expect(caret()).toEqual([two, 0]);
    expect(page.box().childNodes).toHaveLength(2);
  });

  it("leaves the caret of an input method's text alone", async () => {
    const { page, one, caret } = await parted();
    const composing = { bubbles: true, isComposing: true };
    page.box().dispatchEvent(new InputEvent("input", composing));
    expect(caret()).toEqual([one, 4]);
  });

  it("outlives whatever comes of its file and home", async () => {
    const page = open(file("one"));
    const box = page.box();
    await page.editTo("two");
    const states: FileState[] = [
      { kind: "loading" },
      { kind: "failed", why: "No such file." },
      { kind: "too_large", size: 9_000_000, limit: 2_097_152 },
      textState("three"),
    ];
    const asleep = { ...home, state: { kind: "asleep" as const } };
    const changes = [
      ...states.map((state) => ({ file: file("", { state, version: null }) })),
      { file: null },
      { home: asleep },
    ];
    for (const change of changes) {
      page.set(change);
      expect(page.target.contains(box)).toBe(true);
      expect(page.box()).toBe(box);
      expect(box.textContent).toBe("two");
      expect(box.getAttribute("contenteditable")).toBe("plaintext-only");
      expect(page.buttons()).toEqual(["Cancel", "Save"]);
      expect(page.button("Save").disabled).toBe(false);
      expect(page.text()).toContain("3 bytes");
    }
  });
});

describe("Word wrap", () => {
  const markdown: FileState = {
    kind: "text",
    size: 1,
    text: "a",
    markdown: [],
  };
  const pressed = (page: ReturnType<typeof open>) =>
    page.wrap()?.getAttribute("aria-pressed");
  const wraps = (page: ReturnType<typeof open>) =>
    page.box().classList.contains("wrap");
  /** Presses it, and waits until the page has taken the press. */
  const toggle = async (page: ReturnType<typeof open>) => {
    const was = pressed(page);
    page.wrap()!.click();
    await until(() => expect(pressed(page)).not.toBe(was));
  };

  it("is one button through Edit and Cancel", async () => {
    const page = open(file("one"));
    const button = page.wrap()!;
    expect(pressed(page)).toBe("false");
    await page.editTo("one");
    expect(page.wrap()).toBe(button);
    expect(pressed(page)).toBe("false");
    page.press("Cancel");
    await until(() => expect(page.buttons()).toEqual(["Edit", "Download"]));
    expect(page.wrap()).toBe(button);
  });

  it("is an icon, named for a screen reader and a pointer", () => {
    const button = open(file("one")).wrap()!;
    expect(button.querySelector("svg")).not.toBeNull();
    expect(button.textContent.trim()).toBe("");
    expect(button.getAttribute("aria-label")).toBe("Word wrap");
    expect(button.title).toBe("Word wrap");
  });

  it("is outside the head, and before the text for the keyboard", () => {
    const page = open(file("one"));
    const button = page.wrap()!;
    expect(button.closest("header")).toBeNull();
    const after = Node.DOCUMENT_POSITION_FOLLOWING;
    expect(button.compareDocumentPosition(page.box()) & after).toBe(after);
    expect(button.tabIndex).toBe(0);
  });

  it("is over a rendered file's source alone, from Edit to Cancel", async () => {
    const page = open(file("", { name: "a.md", state: markdown }));
    expect(page.wrap()).toBeNull();
    page.press("Edit");
    await until(() => expect(pressed(page)).toBe("false"));
    page.press("Cancel");
    await until(() => expect(page.box()).toBeNull());
    expect(page.wrap()).toBeNull();
  });

  it.each<[string, Partial<FileView>]>([
    [
      "a rendered file with no Edit",
      { name: "a.md", state: markdown, editable: false },
    ],
    ["a picture", { name: "a.svg" }],
    [
      "a file that isn't text",
      { name: "a.bin", state: { kind: "binary", size: 1, data: "AA==" } },
    ],
  ])("isn't there for %s", (_, change) => {
    expect(open(file("<svg/>", change)).wrap()).toBeNull();
  });

  it("wraps the text, and no longer at a second press", async () => {
    const page = open(file("one"));
    expect(wraps(page)).toBe(false);
    await toggle(page);
    expect(pressed(page)).toBe("true");
    expect(wraps(page)).toBe(true);
    expect(localStorage.getItem("lexe-bot:word-wrap")).toBe("on");
    await toggle(page);
    expect(pressed(page)).toBe("false");
    expect(wraps(page)).toBe(false);
    expect(localStorage.getItem("lexe-bot:word-wrap")).toBeNull();
  });

  it("wraps from the start where it was left on", () => {
    device.setWordWrap(true);
    const page = open(file("one"));
    expect(pressed(page)).toBe("true");
    expect(wraps(page)).toBe(true);
  });

  it("changes nothing in the text being edited, nor what a save sends", async () => {
    const page = open(file("one\n"));
    await page.editTo("one\n");
    await toggle(page);
    expect(edits.unsaved).toBe(false);

    page.type("a  \nb\n");
    page.box().append("c");
    const nodes = [...page.box().childNodes];
    expect(nodes).toHaveLength(2);
    page.box().dispatchEvent(new Event("input", { bubbles: true }));
    expect(edits.unsaved).toBe(true);
    /** What Save sends, from a save that fails. */
    const sent = async () => {
      dispatch.mockImplementation(() => page.saving({ ...FAILED }));
      await page.save();
      return dispatch.mock.lastCall![0];
    };
    const wrapped = await sent();
    await toggle(page);
    expect(wraps(page)).toBe(false);
    const after = [...page.box().childNodes];
    expect(after).toHaveLength(2);
    for (const [i, node] of nodes.entries()) expect(after[i]).toBe(node);
    expect(edits.unsaved).toBe(true);
    expect(wrapped).toMatchObject({ kind: "save_file", text: "a  \nb\nc\n" });
    expect(await sent()).toEqual(wrapped);
  });

  it("takes no focus at a press, not even at a double click's", () => {
    const button = open(file("one")).wrap()!;
    for (const detail of [1, 2]) {
      const init = { bubbles: true, cancelable: true, detail };
      const down = new MouseEvent("mousedown", init);
      button.dispatchEvent(down);
      expect(down.defaultPrevented).toBe(true);
    }
  });

  it("takes both clicks of a double click", async () => {
    const page = open(file("one"));
    for (const [detail, now] of [
      [1, "true"],
      [2, "false"],
    ] as const) {
      page
        .wrap()!
        .dispatchEvent(new MouseEvent("click", { bubbles: true, detail }));
      await until(() => expect(pressed(page)).toBe(now));
    }
  });

  it("works while a save is under way", async () => {
    const page = open(file("one"));
    await page.editTo("two");
    dispatch.mockImplementation(() => page.saving(WAITING));
    await page.save();
    expect(page.buttons()).toEqual(["Cancel", "Saving"]);
    expect(page.wrap()!.disabled).toBe(false);
    await toggle(page);
    expect(wraps(page)).toBe(true);
  });

  describe("in a page that scrolls", () => {
    /** An edit in such a page, its caret in the text. */
    async function scrolling() {
      const page = open(file("one\ntwo"));
      page.target.className = "files";
      await page.editTo("one\ntwo");
      getSelection()?.collapse(page.box().firstChild, 2);
      return page;
    }

    it("toggles where the browser tells no caret position", async () => {
      expect(document.caretPositionFromPoint).toBeUndefined();
      expect(document.caretRangeFromPoint).toBeUndefined();
      const page = await scrolling();
      await toggle(page);
      expect(wraps(page)).toBe(true);
      await toggle(page);
      expect(wraps(page)).toBe(false);
    });

    it("toggles where no character has a box", async () => {
      const page = await scrolling();
      const position = { offsetNode: page.box().firstChild!, offset: 0 };
      const at = vi.fn(() => position);
      Object.assign(document, { caretPositionFromPoint: at });
      try {
        await toggle(page);
        expect(wraps(page)).toBe(true);
        expect(at).toHaveBeenCalled();
        await toggle(page);
        expect(wraps(page)).toBe(false);
      } finally {
        Reflect.deleteProperty(document, "caretPositionFromPoint");
      }
    });
  });
});
