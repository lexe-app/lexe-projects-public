// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import themeScript from "../../public/theme.js?raw";
import { startApp } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

/** The system's colours, which a test turns dark or light. */
let system: { matches: boolean; turn(dark: boolean): void };

beforeEach(() => {
  vi.resetModules();
  const listeners: (() => void)[] = [];
  system = {
    matches: false,
    turn(dark) {
      this.matches = dark;
      for (const listener of listeners) listener();
    },
  };
  // Every other query, as of a wide screen and a mouse, never changes.
  vi.stubGlobal("matchMedia", (query: string) => ({
    get matches() {
      return query === "(prefers-color-scheme: dark)" && system.matches;
    },
    addEventListener: (_: string, listener: () => void) =>
      listeners.push(listener),
    removeEventListener: () => {},
  }));
  document.head.innerHTML = `
    <meta name="theme-color" content="#ffffff" data-theme="light" />
    <meta name="theme-color" content="#141819" data-theme="dark" />`;
  delete document.documentElement.dataset.theme;
});
afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

/** Loads the page's theme script, as <head> does before the first paint. */
const loadTheme = () => new Function(themeScript)();
const theme = () => document.documentElement.dataset.theme;
/** Stores `choice` as another tab of this origin does. */
function chooseElsewhere(choice: string) {
  localStorage.setItem("lexe-bot:theme", choice);
  window.dispatchEvent(
    new StorageEvent("storage", { key: "lexe-bot:theme", newValue: choice }),
  );
}
/** The theme each bar colour is for, while the browser uses it. */
const bar = () =>
  [...document.querySelectorAll<HTMLMetaElement>("meta")]
    .filter((meta) => meta.media === "all")
    .map((meta) => meta.dataset.theme);

describe("the theme", () => {
  it("is the system's, as it changes, until one is chosen", () => {
    system.matches = true;
    loadTheme();
    expect(theme()).toBe("dark");
    expect(bar()).toEqual(["dark"]);
    system.turn(false);
    expect(theme()).toBe("light");
    expect(bar()).toEqual(["light"]);
  });

  it("is the one chosen here from the first paint, over the system's", () => {
    localStorage.setItem("lexe-bot:theme", "dark");
    loadTheme();
    expect(theme()).toBe("dark");
    system.turn(false);
    expect(theme()).toBe("dark");
  });

  it("is chosen in Settings, kept, and applied at once", async () => {
    loadTheme();
    const { target, shows, flushSync } = await startApp(
      "signed_in",
      "/settings?detail=appearance",
    );
    await shows("Appearance");
    const choice = (name: string) =>
      [...target.querySelectorAll("label.option")]
        .find((label) => label.textContent?.trim() === name)!
        .querySelector("input")!;
    expect(choice("System").checked).toBe(true);

    choice("Dark").click();
    flushSync();
    expect(choice("Dark").checked).toBe(true);
    expect(localStorage.getItem("lexe-bot:theme")).toBe("dark");
    expect(theme()).toBe("dark");
    expect(bar()).toEqual(["dark"]);

    // Kept for the next load.
    delete document.documentElement.dataset.theme;
    loadTheme();
    expect(theme()).toBe("dark");

    choice("System").click();
    flushSync();
    expect(localStorage.getItem("lexe-bot:theme")).toBeNull();
    expect(theme()).toBe("light");

    // Chosen in another tab.
    chooseElsewhere("light");
    flushSync();
    expect(choice("Light").checked).toBe(true);
  });

  it("follows a choice made in another tab", () => {
    loadTheme();
    chooseElsewhere("dark");
    expect(theme()).toBe("dark");
  });
});
