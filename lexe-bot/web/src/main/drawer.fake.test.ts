// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

const until = (check: () => void, timeout = 20_000) =>
  vi.waitFor(check, { timeout, interval: 10 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

/** A phone's width, at which no other query matches. */
function narrow() {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query === "(max-width: 879px)",
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
}

/** The signed-in app on the fake, in a narrow window, with no chat open. */
async function startMain() {
  vi.resetModules();
  narrow();
  const { views } = await startFake("signed_in");
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("./Main.svelte")).default;
  await until(() => expect(views.session?.kind).toBe("ready"));
  await until(() => expect(views.homes).not.toHaveLength(0));
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");

  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(Main, {
    target,
    props: { route: { page: "chat", chat: null }, account: session.account },
  });
  unmountApp = () => unmount(app);
  flushSync();
  return { flushSync, target };
}

const button = (name: string, within: Element = document.body) =>
  [...within.querySelectorAll<HTMLElement>("button")].find(
    (e) => (e.getAttribute("aria-label") ?? words(e)) === name,
  );
const drawer = () => document.querySelector(".drawer");
const view = () => document.querySelector<HTMLDialogElement>("dialog.desktop");

describe("the sidebar's drawer, in a narrow window", () => {
  it("opens the desktop with no chat open, staying open under it", {
    timeout: 60_000,
  }, async () => {
    const { flushSync, target } = await startMain();

    button("Chats and homes", target)!.click();
    flushSync();
    const desktop = button("Desktop", drawer()!)!;
    desktop.click();
    await until(() =>
      expect(words(view())).toContain("The fake has no desktop."),
    );

    // The view's Escape is its own: the drawer stays open under it.
    const close = button("Close", view()!)!;
    close.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
    );
    flushSync();
    expect(drawer()).not.toBeNull();

    // Closed, the view gives the focus back to the drawer's button.
    close.click();
    await until(() => expect(view()).toBeNull());
    expect(document.activeElement).toBe(desktop);
  });

  it("closes on Escape, which it takes from the page under it", {
    timeout: 60_000,
  }, async () => {
    const { flushSync, target } = await startMain();
    /** Presses Escape; whether something took it. */
    const pressEscape = () => {
      const key = { key: "Escape", bubbles: true, cancelable: true };
      const e = new KeyboardEvent("keydown", key);
      document.body.dispatchEvent(e);
      flushSync();
      return e.defaultPrevented;
    };
    expect(pressEscape()).toBe(false);
    button("Chats and homes", target)!.click();
    flushSync();
    expect(drawer()).not.toBeNull();
    expect(pressEscape()).toBe(true);
    expect(drawer()).toBeNull();
  });

  it("gives each home one line, which opens it in Settings", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    narrow();
    history.replaceState(null, "", "/");
    const { views } = await startFake("no_credit");
    const { flushSync, mount, unmount } = await import("svelte");
    const App = (await import("../App.svelte")).default;
    const target = document.body.appendChild(document.createElement("div"));
    const app = mount(App, { target });
    unmountApp = () => unmount(app);
    await until(() =>
      expect(views.credits?.summary?.standing.kind).toBe("out"),
    );
    await until(() => expect(button("Chats and homes", target)).toBeDefined());

    button("Chats and homes", target)!.click();
    flushSync();
    // Want of credit is the credits line's to say, so the cloud home keeps
    // only its Desktop; the laptop is not paired.
    const lines = () => [...drawer()!.querySelectorAll(".home")];
    expect(lines().map(words)).toEqual(["Cloud", "Work laptop Not paired"]);
    expect(drawer()!.querySelector(".under")).toBeNull();
    expect(button("Desktop", lines()[0])).toBeDefined();

    lines()[1].querySelector("a")!.click();
    await until(() => expect(drawer()).toBeNull());
    expect(new URLSearchParams(location.search).get("detail")).toBe(
      `home/${views.homes.find((home) => home.kind === "machine")?.id}`,
    );
    await until(() =>
      expect(words(document.activeElement)).toBe("Work laptop"),
    );
  });

  it("gives way to the credit page that the desktop's view opens", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    narrow();
    history.replaceState(null, "", "/");
    const { views } = await startFake("no_credit");
    // The app, after the fake, so that both use the same Svelte and views.
    const { flushSync, mount, unmount } = await import("svelte");
    const App = (await import("../App.svelte")).default;
    const target = document.body.appendChild(document.createElement("div"));
    const app = mount(App, { target });
    unmountApp = () => unmount(app);
    await until(() =>
      expect(views.credits?.summary?.standing.kind).toBe("out"),
    );
    await until(() => expect(button("Chats and homes", target)).toBeDefined());

    button("Chats and homes", target)!.click();
    flushSync();
    button("Desktop", drawer()!)!.click();
    const credit = () => view()?.querySelector<HTMLAnchorElement>(".over a");
    await until(() => expect(words(credit())).toBe("See your credit"));
    credit()!.click();
    await until(() => expect(view()).toBeNull());
    await until(() => expect(drawer()).toBeNull());
    expect(location.pathname).toBe("/credits");
  });
});
