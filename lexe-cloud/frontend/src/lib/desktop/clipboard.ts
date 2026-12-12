/**
 * The clipboard the desktop shares with the browser, as text. What the
 * desktop copies goes to the browser's clipboard as soon as it is copied;
 * the browser's clipboard goes to the desktop only when the user pastes
 * into it. Every program in the desktop can read its clipboard, so a secret
 * copied for something else must not arrive there because the tab got
 * focus.
 *
 * A paste takes its text from the browser's own `paste` event, which needs
 * no permission. noVNC's keyboard cancels every key it sees, so the paste
 * shortcut goes past it to the browser, and on to the desktop after the
 * text. Only text copied on the computer since goes in, so that otherwise
 * the desktop pastes what it holds itself, which may be more than text, or
 * newer than what the browser refused to take from it.
 *
 * The paste keys the page presses itself, as for a Mac's Cmd+V, always
 * paste text: a terminal reads them as a paste of the primary selection,
 * which holds whatever was selected last, so the page first has Xvnc set
 * both selections to the text copied last. Ctrl+V stays the desktop's own
 * paste on a Mac, with all that the desktop copied.
 */

/** Xvnc's `MaxCutText`: the most clipboard bytes it takes from noVNC. */
export const MAX_CUT_TEXT = 262_144;

/** What the clipboard does to the desktop: part of noVNC's `RFB`. */
export interface Desktop {
  clipboardPasteFrom(text: string): void;
  sendKey(keysym: number, code: string, down: boolean): void;
}

/** What the clipboard does in the browser. */
export interface Browser {
  /** Dispatches `event` again, for noVNC's keyboard. */
  replay(event: KeyboardEvent): void;
  writeText(text: string): Promise<void>;
}

/** A key for the desktop: its X keysym and the physical key. */
type Key = readonly [keysym: number, code: string];

const SHIFT: Key = [0xffe1, "ShiftLeft"];
const CONTROL: Key = [0xffe3, "ControlLeft"];
const INSERT: Key = [0xff63, "Insert"];
const DELETE: Key = [0xffff, "Delete"];

/**
 * The Cmd keys' keysyms as noVNC's keyboard sends them on a Mac
 * (`input/keyboard.js`): left Cmd as Alt_L, right Cmd as Super_L. Xvnc
 * reads the physical key, so the desktop sees Super either way.
 */
const CMD_KEYSYMS: Record<string, number> = {
  MetaLeft: 0xffe9,
  MetaRight: 0xffeb,
};

/**
 * The keys that copy, cut and paste alike in the desktop's browser and
 * GTK's text fields, and copy and paste in its terminal, which reads Ctrl+C
 * and Ctrl+V as an interrupt and a literal next key. The terminal pastes
 * the primary selection on Shift+Insert, which Xvnc sets along with the
 * clipboard when the page sends it text.
 */
const CHORDS = {
  copy: [CONTROL, INSERT],
  cut: [SHIFT, DELETE],
  paste: [SHIFT, INSERT],
} as const satisfies Record<string, readonly Key[]>;

export type Action = keyof typeof CHORDS;

/** The Mac's clipboard shortcuts, by letter. */
const MAC_SHORTCUTS: Record<string, Action> = {
  c: "copy",
  x: "cut",
  v: "paste",
};

/** What became of a paste. */
export type Pasted = "pasted" | "too-long";

/** Whether noVNC's keyboard treats this browser as a Mac's (or an iPad's). */
export function isMac(): boolean {
  return /mac|iphone|ipad|ipod/i.test(navigator.platform);
}

/**
 * The clipboard action a key press asks for: on a Mac Cmd+C, Cmd+X or
 * Cmd+V, which the desktop would otherwise read as Super with the letter;
 * elsewhere a paste shortcut, Ctrl+V, Ctrl+Shift+V or Shift+Insert, as
 * only a paste needs the browser.
 */
export function shortcut(
  press: Pick<
    KeyboardEvent,
    "key" | "code" | "altKey" | "ctrlKey" | "metaKey" | "shiftKey"
  >,
  mac: boolean,
): Action | undefined {
  const { altKey: alt, ctrlKey: ctrl, metaKey: meta, shiftKey: shift } = press;
  if (mac) {
    return meta && !alt && !ctrl && !shift
      ? MAC_SHORTCUTS[letter(press)]
      : undefined;
  }
  if (alt || meta) return undefined;
  if (ctrl && letter(press) === "v") return "paste";
  if (shift && !ctrl && press.key === "Insert") return "paste";
  return undefined;
}

/**
 * The letter a key press names: its own, or on a layout without Latin
 * letters the letter at its place on a US keyboard, as shortcuts read it.
 */
function letter({ key, code }: Pick<KeyboardEvent, "key" | "code">): string {
  if (/^[a-z]$/i.test(key)) return key.toLowerCase();
  return code.startsWith("Key") ? code.slice(3).toLowerCase() : "";
}

/**
 * Whether Xvnc takes `text`, which noVNC sends as UTF-8 with CRLF line
 * endings and a NUL. Xvnc drops a longer text, and so pastes nothing.
 */
export function fitsDesktop(text: string): boolean {
  const sent = `${text.replace(/\r\n|\r|\n/g, "\r\n")}\0`;
  return new TextEncoder().encode(sent).length <= MAX_CUT_TEXT;
}

/** This browser. noVNC's keyboard takes a replayed event untrusted. */
const BROWSER: Browser = {
  replay(event) {
    event.target?.dispatchEvent(
      new KeyboardEvent(event.type, {
        key: event.key,
        code: event.code,
        location: event.location,
        repeat: event.repeat,
        altKey: event.altKey,
        ctrlKey: event.ctrlKey,
        metaKey: event.metaKey,
        shiftKey: event.shiftKey,
        modifierCapsLock: event.getModifierState("CapsLock"),
        modifierNumLock: event.getModifierState("NumLock"),
      }),
    );
  },
  writeText: (text) => navigator.clipboard.writeText(text),
};

/**
 * The desktop's clipboard, between the browser and noVNC: feed it the
 * desktop's key events before noVNC sees them, its paste events, and what
 * the desktop copies.
 */
export class DesktopClipboard {
  readonly #desktop: Desktop;
  readonly #mac: boolean;
  readonly #browser: Browser;
  /**
   * The browser's clipboard text as this page last knew it: what it wrote
   * there, or pasted into the desktop.
   */
  #browserText: string | undefined;
  /**
   * The desktop's clipboard text as this page last knew it: what the
   * desktop copied, or the page pasted into it.
   */
  #desktopText: string | undefined;
  /** On a Mac, the Cmd keys down, which noVNC has sent down. */
  readonly #cmd = new Set<string>();
  /**
   * Elsewhere, the paste shortcut the browser is pasting for, which goes
   * on to noVNC after the text.
   */
  #shortcut: KeyboardEvent | undefined;

  constructor(desktop: Desktop, mac: boolean, browser = BROWSER) {
    this.#desktop = desktop;
    this.#mac = mac;
    this.#browser = browser;
  }

  /** A key went down, in the capture phase, before noVNC sees it. */
  keydown(event: KeyboardEvent): void {
    // Replayed by `paste`, for noVNC.
    if (!event.isTrusted) return;

    if (this.#mac && event.code in CMD_KEYSYMS) this.#cmd.add(event.code);
    const action = shortcut(event, this.#mac);
    if (!action) return;

    // noVNC would cancel the paste shortcut, and the browser not paste.
    event.stopPropagation();
    if (action === "paste") {
      if (!this.#mac) this.#shortcut = event;
      return;
    }
    event.preventDefault();
    this.#send(CHORDS[action]);
  }

  /** A key went up. */
  keyup(event: KeyboardEvent): void {
    this.#cmd.delete(event.code);
    // Up before the browser pasted: too late to send it down.
    if (event.code === this.#shortcut?.code) this.#shortcut = undefined;
  }

  /** The window lost focus, and noVNC let go of every key. */
  blur(): void {
    this.#cmd.clear();
    this.#shortcut = undefined;
  }

  /**
   * The browser pasted `text` into the desktop: on a paste shortcut, or
   * from its menu. The desktop gets the text if it is new, then its paste
   * keys: the shortcut again, or the page's own.
   */
  paste(text: string): Pasted {
    const shortcut = this.#shortcut;
    this.#shortcut = undefined;

    if (text && text !== this.#browserText) {
      // Copied on the computer since.
      if (!fitsDesktop(text)) return "too-long";
      this.#browserText = this.#desktopText = text;
      this.#desktop.clipboardPasteFrom(text);
    } else if (
      !shortcut &&
      this.#desktopText &&
      fitsDesktop(this.#desktopText)
    ) {
      // The page's own keys paste the primary selection in a terminal, so
      // Xvnc sets both selections to the desktop's text again. A text too
      // long stays the desktop's alone: Xvnc would take the clipboard and
      // paste nothing.
      this.#desktop.clipboardPasteFrom(this.#desktopText);
    }

    if (shortcut) this.#browser.replay(shortcut);
    else this.#send(CHORDS.paste);
    return "pasted";
  }

  /**
   * The desktop copied `text`, which goes to the browser's clipboard if the
   * browser lets it: some refuse a tab without focus or a recent key press.
   * A terminal copies nothing when nothing is selected, which would only
   * empty the browser's clipboard.
   */
  async copied(text: string): Promise<void> {
    if (!text) return;
    this.#desktopText = text;
    try {
      await this.#browser.writeText(text);
      this.#browserText = text;
    } catch {
      // The browser's clipboard is as it was.
    }
  }

  /** Presses `chord` in the desktop, letting go of Cmd meanwhile. */
  #send(chord: readonly Key[]): void {
    const send = (keysym: number, code: string, down: boolean) =>
      this.#desktop.sendKey(keysym, code, down);
    const cmd = [...this.#cmd].map((code): Key => [CMD_KEYSYMS[code], code]);

    for (const [keysym, code] of cmd) send(keysym, code, false);
    for (const [keysym, code] of chord) send(keysym, code, true);
    for (const [keysym, code] of chord.toReversed()) send(keysym, code, false);
    for (const [keysym, code] of cmd) send(keysym, code, true);
  }
}
