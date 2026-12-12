import { describe, expect, it } from "vitest";
import {
  DesktopClipboard,
  fitsDesktop,
  MAX_CUT_TEXT,
  shortcut,
} from "./clipboard";

/** A key event as the browser would fire it, recording what is done to it. */
function press(code: string, key: string, mods: Partial<KeyboardEvent> = {}) {
  const event = {
    type: "keydown",
    code,
    key,
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    isTrusted: true,
    ...mods,
    prevented: false,
    stopped: false,
    preventDefault() {
      event.prevented = true;
    },
    stopPropagation() {
      event.stopped = true;
    },
  };
  return event as typeof event & KeyboardEvent;
}

const CMD = { metaKey: true };
const CTRL = { ctrlKey: true };
const SHIFT = { shiftKey: true };

/**
 * A clipboard on a fake desktop and browser, logging what reaches the
 * desktop. The browser takes what is written unless `refuse` is set.
 */
function setup(mac: boolean) {
  const log: string[] = [];
  const browser = {
    refuse: false,
    replay: (event: KeyboardEvent) => log.push(`replay ${event.code}`),
    writeText: async (_text: string) => {
      if (browser.refuse) throw new Error("Refused");
    },
  };
  const clipboard = new DesktopClipboard(
    {
      clipboardPasteFrom: (text) => log.push(`text ${text}`),
      sendKey: (keysym, code, down) =>
        log.push(`${down ? "down" : "up"} ${code} ${keysym.toString(16)}`),
    },
    mac,
    browser,
  );
  return { browser, clipboard, log };
}

/** The desktop's paste keys, without Cmd. */
const PASTE_KEYS = [
  "down ShiftLeft ffe1",
  "down Insert ff63",
  "up Insert ff63",
  "up ShiftLeft ffe1",
];

/** Pastes `text` on Ctrl+V, the desktop's own shortcut off a Mac. */
function ctrlV(clipboard: DesktopClipboard, text: string) {
  clipboard.keydown(press("KeyV", "v", CTRL));
  return clipboard.paste(text);
}

describe("the clipboard shortcuts", () => {
  it("are Cmd+C, Cmd+X and Cmd+V on a Mac", () => {
    expect(shortcut(press("KeyC", "c", CMD), true)).toBe("copy");
    expect(shortcut(press("KeyX", "x", CMD), true)).toBe("cut");
    expect(shortcut(press("KeyV", "v", CMD), true)).toBe("paste");

    // Anything else goes to the desktop as pressed.
    expect(shortcut(press("KeyA", "a", CMD), true)).toBeUndefined();
    expect(shortcut(press("KeyV", "v", CTRL), true)).toBeUndefined();
    expect(shortcut(press("KeyV", "v", { ...CMD, ...SHIFT }), true)).toBe(
      undefined,
    );
    expect(shortcut(press("KeyV", "v", { ...CMD, altKey: true }), true)).toBe(
      undefined,
    );
  });

  it("are only the paste shortcuts elsewhere", () => {
    expect(shortcut(press("KeyV", "v", CTRL), false)).toBe("paste");
    expect(shortcut(press("KeyV", "V", { ...CTRL, ...SHIFT }), false)).toBe(
      "paste",
    );
    expect(shortcut(press("Insert", "Insert", SHIFT), false)).toBe("paste");

    // The desktop copies on its own shortcuts, and pastes without the
    // browser's clipboard on its own too.
    expect(shortcut(press("KeyC", "c", CTRL), false)).toBeUndefined();
    expect(shortcut(press("KeyX", "x", CTRL), false)).toBeUndefined();
    expect(shortcut(press("Insert", "Insert", CTRL), false)).toBeUndefined();
    expect(shortcut(press("KeyV", "v", CMD), false)).toBeUndefined();
    // AltGr, on Windows.
    expect(
      shortcut(press("KeyV", "v", { ...CTRL, altKey: true }), false),
    ).toBeUndefined();
  });

  it("follow the letter the key types, or its place without Latin letters", () => {
    // Dvorak: the letter V is where QWERTY has a period.
    expect(shortcut(press("Period", "v", CMD), true)).toBe("paste");
    expect(shortcut(press("KeyV", "k", CMD), true)).toBeUndefined();
    // Russian: V's place types м.
    expect(shortcut(press("KeyV", "м", CMD), true)).toBe("paste");
    expect(shortcut(press("KeyV", "м", CTRL), false)).toBe("paste");
  });
});

describe("on a Mac", () => {
  it("copies and cuts in the desktop, letting go of Cmd meanwhile", () => {
    const { clipboard, log } = setup(true);
    clipboard.keydown(press("MetaLeft", "Meta", CMD));

    const copy = press("KeyC", "c", CMD);
    clipboard.keydown(copy);
    expect(copy.prevented && copy.stopped).toBe(true);
    expect(log).toEqual([
      "up MetaLeft ffe9",
      "down ControlLeft ffe3",
      "down Insert ff63",
      "up Insert ff63",
      "up ControlLeft ffe3",
      "down MetaLeft ffe9",
    ]);

    log.length = 0;
    clipboard.keydown(press("KeyX", "x", CMD));
    expect(log).toEqual([
      "up MetaLeft ffe9",
      "down ShiftLeft ffe1",
      "down Delete ffff",
      "up Delete ffff",
      "up ShiftLeft ffe1",
      "down MetaLeft ffe9",
    ]);
  });

  it("lets the browser paste, then sends the text before the paste keys", () => {
    const { clipboard, log } = setup(true);
    clipboard.keydown(press("MetaRight", "Meta", CMD));

    const paste = press("KeyV", "v", CMD);
    clipboard.keydown(paste);
    expect(paste.stopped).toBe(true);
    expect(paste.prevented).toBe(false);
    expect(log).toEqual([]);

    expect(clipboard.paste("hello")).toBe("pasted");
    expect(log).toEqual([
      "text hello",
      "up MetaRight ffeb",
      "down ShiftLeft ffe1",
      "down Insert ff63",
      "up Insert ff63",
      "up ShiftLeft ffe1",
      "down MetaRight ffeb",
    ]);
  });

  it("forgets Cmd once it is up, or the window lost focus", () => {
    const { clipboard, log } = setup(true);
    clipboard.keydown(press("MetaLeft", "Meta", CMD));
    clipboard.keyup(press("MetaLeft", "Meta"));
    clipboard.keydown(press("MetaRight", "Meta", CMD));
    clipboard.blur();

    // As from the browser's menu.
    clipboard.paste("hello");
    expect(log).toEqual(["text hello", ...PASTE_KEYS]);
  });

  it("pastes the text copied last, wherever it was copied", async () => {
    const { browser, clipboard, log } = setup(true);

    // Nothing copied anywhere: the paste keys alone.
    clipboard.paste("");
    expect(log).toEqual(PASTE_KEYS);

    // The same text again goes in again, for the terminal, which pastes
    // the primary selection.
    log.length = 0;
    clipboard.paste("hello");
    clipboard.paste("hello");
    expect(log).toEqual([
      "text hello",
      ...PASTE_KEYS,
      "text hello",
      ...PASTE_KEYS,
    ]);

    // What the desktop copied since, whether or not the browser took it.
    log.length = 0;
    await clipboard.copied("copied");
    clipboard.paste("copied");
    browser.refuse = true;
    await clipboard.copied("refused");
    clipboard.paste("copied");
    expect(log).toEqual([
      "text copied",
      ...PASTE_KEYS,
      "text refused",
      ...PASTE_KEYS,
    ]);

    // Text copied on the computer since comes first.
    log.length = 0;
    clipboard.paste("newer");
    expect(log).toEqual(["text newer", ...PASTE_KEYS]);
  });

  it("leaves a text too long for Xvnc to the desktop", async () => {
    const { clipboard, log } = setup(true);
    const long = "a".repeat(MAX_CUT_TEXT);
    await clipboard.copied(long);
    clipboard.paste(long);
    expect(log).toEqual(PASTE_KEYS);
  });
});

describe("elsewhere", () => {
  it("lets the browser paste, then replays the shortcut after the text", () => {
    const { clipboard, log } = setup(false);
    const paste = press("KeyV", "v", CTRL);
    clipboard.keydown(paste);
    expect(paste.stopped).toBe(true);
    expect(paste.prevented).toBe(false);

    clipboard.paste("hello");
    expect(log).toEqual(["text hello", "replay KeyV"]);

    // The same text again: the shortcut alone.
    log.length = 0;
    clipboard.keydown(paste);
    clipboard.paste("hello");
    expect(log).toEqual(["replay KeyV"]);

    // A paste from the browser's menu presses the desktop's paste keys.
    log.length = 0;
    clipboard.paste("again");
    expect(log).toEqual(["text again", ...PASTE_KEYS]);
  });

  it("does not replay a shortcut let go before the browser pasted", () => {
    const { clipboard, log } = setup(false);
    clipboard.keydown(press("Insert", "Insert", SHIFT));
    clipboard.keyup(press("Insert", "Insert", SHIFT));
    clipboard.paste("hello");
    expect(log).not.toContain("replay Insert");
  });

  it("lets its own replays through to noVNC", () => {
    const { clipboard } = setup(false);
    const replayed = press("KeyV", "v", { ...CTRL, isTrusted: false });
    clipboard.keydown(replayed);
    expect(replayed.stopped).toBe(false);
  });
});

describe("a paste", () => {
  it("sends new text, then the paste keys", () => {
    const { clipboard, log } = setup(false);
    expect(clipboard.paste("hello")).toBe("pasted");
    expect(log).toEqual(["text hello", ...PASTE_KEYS]);
  });

  it("sends only the desktop's own shortcut for text it has, or none", () => {
    const { clipboard, log } = setup(false);
    ctrlV(clipboard, "hello");
    log.length = 0;

    // The desktop pastes what it holds, which may be more than the text.
    expect(ctrlV(clipboard, "hello")).toBe("pasted");
    expect(ctrlV(clipboard, "")).toBe("pasted");
    expect(log).toEqual(["replay KeyV", "replay KeyV"]);
  });

  it("knows what the desktop copied once the browser took it", async () => {
    const { browser, clipboard, log } = setup(false);
    await clipboard.copied("copied");
    ctrlV(clipboard, "copied");
    expect(log).toEqual(["replay KeyV"]);

    // A refused copy leaves the browser's clipboard as it was, so pasting
    // it pastes the desktop's newer copy.
    log.length = 0;
    browser.refuse = true;
    await clipboard.copied("newer");
    ctrlV(clipboard, "copied");
    expect(log).toEqual(["replay KeyV"]);
    ctrlV(clipboard, "newer");
    expect(log).toContain("text newer");
  });

  it("sends nothing at all when the text is too long for the desktop", () => {
    const { clipboard, log } = setup(false);
    clipboard.keydown(press("KeyV", "v", CTRL));
    expect(clipboard.paste("a".repeat(MAX_CUT_TEXT))).toBe("too-long");
    expect(log).toEqual([]);
  });

  it("fits the desktop as noVNC sends it: UTF-8, CRLF and a NUL", () => {
    expect(fitsDesktop("a".repeat(MAX_CUT_TEXT - 1))).toBe(true);
    expect(fitsDesktop("a".repeat(MAX_CUT_TEXT))).toBe(false);
    // Two bytes per line.
    expect(fitsDesktop("\n".repeat(MAX_CUT_TEXT / 2 - 1))).toBe(true);
    expect(fitsDesktop("\n".repeat(MAX_CUT_TEXT / 2))).toBe(false);
    // Three bytes per character, and four per emoji.
    expect(fitsDesktop("漢".repeat((MAX_CUT_TEXT - 1) / 3))).toBe(true);
    expect(fitsDesktop("🙂".repeat(MAX_CUT_TEXT / 4))).toBe(false);
  });
});
