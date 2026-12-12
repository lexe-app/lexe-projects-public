/**
 * What the user chose for this device alone: whether a turn's end notifies,
 * and the page's theme. Kept in this origin's `localStorage`, never sent.
 */

/** "on" while a turn's end notifies; absent while it doesn't. */
const NOTIFY = "lexe-bot:notify";

/**
 * "light" or "dark" while one is chosen over the system's; absent while it
 * isn't. public/theme.js reads it too, and takes a choice made here from an
 * event of this name.
 */
const THEME = "lexe-bot:theme";

/** The page's colours: the system's, or always light or dark. */
export type Theme = "system" | "light" | "dark";

class DeviceChoices {
  /** Whether a turn's end notifies, where the browser lets it. */
  notify = $state(read(NOTIFY) === "on");

  theme = $state<Theme>(themeOf(read(THEME)));

  constructor() {
    // A choice made in another tab.
    window.addEventListener("storage", (e) => {
      if (e.key !== null && e.key !== NOTIFY && e.key !== THEME) return;
      this.notify = read(NOTIFY) === "on";
      this.theme = themeOf(read(THEME));
    });
  }

  setNotify(on: boolean): void {
    this.notify = on;
    write(NOTIFY, on ? "on" : null);
  }

  setTheme(theme: Theme): void {
    this.theme = theme;
    write(THEME, theme === "system" ? null : theme);
    window.dispatchEvent(new CustomEvent(THEME, { detail: theme }));
  }
}

export const device = new DeviceChoices();

function themeOf(stored: string | null): Theme {
  return stored === "light" || stored === "dark" ? stored : "system";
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
