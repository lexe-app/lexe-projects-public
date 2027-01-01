/**
 * What the user chose for this device alone: whether a turn's end notifies,
 * whether the sidebar is collapsed, the page's theme, the key that sends a
 * message, and whether a file's text wraps. Kept in this origin's
 * `localStorage`, never sent.
 */

/** "on" while the user wants notifications, even if permission is denied. */
const NOTIFY = "lexe-bot:notify";

/**
 * "collapsed" while the sidebar is; absent while it is open. Read as the page
 * opens, and not followed from another tab, so that a window's layout changes
 * only by its own button.
 */
const SIDEBAR = "lexe-bot:sidebar";

/**
 * "light" or "dark" while one is chosen over the system's; absent while it
 * isn't. public/theme.js reads it too, and takes a choice made here from an
 * event of this name.
 */
const THEME = "lexe-bot:theme";

/** "mod-enter" while Cmd+Enter or Ctrl+Enter sends; absent while Enter does. */
const SEND_WITH = "lexe-bot:send-with";

/** "on" while the lines of a file's text wrap; absent while they don't. */
const WORD_WRAP = "lexe-bot:word-wrap";

/** The keys whose change in another tab this one follows. */
const KEYS = [NOTIFY, THEME, SEND_WITH, WORD_WRAP];

/** The page's colours: the system's, or always light or dark. */
export type Theme = "system" | "light" | "dark";

/** What sends a message: Enter, or only Cmd+Enter or Ctrl+Enter. */
export type SendWith = "enter" | "mod-enter";

class DeviceChoices {
  /** Whether a turn's end notifies, where the browser lets it. */
  notify = $state(read(NOTIFY) === "on");

  /** Whether the sidebar is collapsed, on a screen wide enough to show it. */
  sidebarCollapsed = $state(read(SIDEBAR) === "collapsed");

  theme = $state<Theme>(themeOf(read(THEME)));

  /** The key that sends a message, but on a touch screen: see `composerKey`. */
  sendWith = $state<SendWith>(sendWithOf(read(SEND_WITH)));

  /** Whether a file's long lines wrap, read or edited, rather than scroll. */
  wordWrap = $state(read(WORD_WRAP) === "on");

  constructor() {
    // A choice made in another tab.
    window.addEventListener("storage", (e) => {
      if (e.key !== null && !KEYS.includes(e.key)) return;
      this.notify = read(NOTIFY) === "on";
      this.theme = themeOf(read(THEME));
      this.sendWith = sendWithOf(read(SEND_WITH));
      this.wordWrap = read(WORD_WRAP) === "on";
    });
  }

  setNotify(on: boolean): void {
    this.notify = on;
    write(NOTIFY, on ? "on" : null);
  }

  setSidebarCollapsed(collapsed: boolean): void {
    this.sidebarCollapsed = collapsed;
    write(SIDEBAR, collapsed ? "collapsed" : null);
  }

  setTheme(theme: Theme): void {
    this.theme = theme;
    write(THEME, theme === "system" ? null : theme);
    window.dispatchEvent(new CustomEvent(THEME, { detail: theme }));
  }

  setSendWith(sendWith: SendWith): void {
    this.sendWith = sendWith;
    write(SEND_WITH, sendWith === "enter" ? null : sendWith);
  }

  setWordWrap(on: boolean): void {
    this.wordWrap = on;
    write(WORD_WRAP, on ? "on" : null);
  }
}

export const device = new DeviceChoices();

function themeOf(stored: string | null): Theme {
  return stored === "light" || stored === "dark" ? stored : "system";
}

function sendWithOf(stored: string | null): SendWith {
  return stored === "mod-enter" ? stored : "enter";
}

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    // Storage is off, so each choice is its default.
    return null;
  }
}

function write(key: string, value: string | null): void {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    // Storage is off, so the choice lasts as long as the page.
  }
}
