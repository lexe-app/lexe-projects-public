// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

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

describe("the sidebar's drawer, in a narrow window", () => {
  it("opens the desktop with no chat open, staying open under it", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    // A phone's width, and no other query matches.
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: query === "(max-width: 879px)",
      addEventListener: () => {},
      removeEventListener: () => {},
    }));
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

    const button = (name: string, within: Element = document.body) =>
      [...within.querySelectorAll<HTMLElement>("button")].find(
        (e) => (e.getAttribute("aria-label") ?? words(e)) === name,
      );
    const drawer = () => target.querySelector(".drawer");
    const view = () =>
      document.querySelector<HTMLDialogElement>("dialog.desktop");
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
});
