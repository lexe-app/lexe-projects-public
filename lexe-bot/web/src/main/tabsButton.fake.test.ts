// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";
import { sizeMessageList } from "../test/list";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 20_000, interval: 10 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

type HappyDom = {
  happyDOM: { setViewport(viewport: { width: number }): void };
};
const { happyDOM } = window as unknown as HappyDom;
const originalWidth = window.innerWidth;

sizeMessageList();

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
  happyDOM.setViewport({ width: originalWidth });
});

/**
 * The app, `width` wide, on the fake's chat whose reply links files, which
 * has no tabs yet.
 */
async function start(width: number) {
  vi.resetModules();
  happyDOM.setViewport({ width });
  const { views, dispatch } = await startFake("files_linked");
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("./Main.svelte")).default;
  const { chatPath, navigate } = await import("../lib/router.svelte");
  const linked = () =>
    views.chats.find((c) => c.title === "What we have on Acme");
  await until(() => expect(linked()).toBeDefined());
  await until(() => expect(views.credits).not.toBeNull());
  const chat = linked()!.id;
  dispatch({ kind: "open_chat", chat });
  await until(() => expect(views.chat?.id).toBe(chat));
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");
  navigate(chatPath(chat));

  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(Main, {
    target,
    props: { route: { page: "chat", chat }, account: session.account },
  });
  unmountApp = () => unmount(app);
  flushSync();

  const head = () => target.querySelector(".chat-head")!;
  const panel = () =>
    document.querySelector<HTMLDialogElement>("dialog.tabs-panel[open]");
  /** The buttons in `e`, by name, in order. */
  const buttons = (e: Element | null) =>
    [...(e?.querySelectorAll<HTMLButtonElement>("button") ?? [])].map(
      (b) => b.getAttribute("aria-label") ?? words(b),
    );
  /** The last control of `e`, which the test fails without. */
  const last = (e: Element | null) => {
    const all = e?.querySelectorAll<HTMLButtonElement>("button");
    const button = all?.[all.length - 1];
    if (!button) throw new Error(`No button in ${words(e)}`);
    return button;
  };
  /** Each tab's name, the one shown starred. */
  const tabs = () =>
    [...(panel()?.querySelectorAll("[role=tab]") ?? [])].map(
      (tab) =>
        `${words(tab)}${tab.getAttribute("aria-selected") === "true" ? "*" : ""}`,
    );
  await until(() => expect(words(head())).toContain("What we have on Acme"));
  return { flushSync, head, panel, buttons, last, tabs };
}

describe("the tabs button, on the fake", () => {
  it("is the last control of the chat's header, or of the panel beside it", {
    timeout: 60_000,
  }, async () => {
    const { flushSync, head, panel, buttons, last, tabs } = await start(1440);

    // A chat with no tabs has it, and neither Desktop nor Files.
    expect(buttons(head())).not.toContain("Desktop");
    expect(buttons(head())).not.toContain("Files");
    expect(last(head()).getAttribute("aria-label")).toBe("Show tabs");
    expect(words(last(head()))).toBe("");

    // It opens the panel on the file browser at the home's top folder; the
    // panel then has it, at its strip's end.
    last(head()).click();
    flushSync();
    expect(tabs()).toEqual(["Cloud*"]);
    expect(panel()?.classList.contains("pane")).toBe(true);
    expect(buttons(head())).not.toContain("Hide tabs");
    expect(buttons(head())).not.toContain("Show tabs");
    const strip = () => panel()!.querySelector(".strip-row");
    expect(last(strip()).getAttribute("aria-label")).toBe("Hide tabs");
    expect(words(last(strip()))).toBe("1 tab");

    // There it hides the panel, and keeps its tabs; the header's has the
    // focus it had.
    last(strip()).focus();
    last(strip()).click();
    await until(() => expect(panel()).toBeNull());
    const shows = last(head());
    expect(shows.getAttribute("aria-label")).toBe("Show tabs");
    expect(words(shows)).toBe("1 tab");
    expect(document.activeElement).toBe(shows);

    // The header's shows it again, its focus going back to the panel's.
    shows.click();
    await until(() => expect(document.activeElement).toBe(last(strip())));
    expect(tabs()).toEqual(["Cloud*"]);
  });

  it("is the last control of the panel over the chat too, which it hides", {
    timeout: 60_000,
  }, async () => {
    const { flushSync, head, panel, last, tabs } = await start(390);
    last(head()).click();
    flushSync();
    expect(tabs()).toEqual(["Cloud*"]);
    expect(panel()?.classList.contains("pane")).toBe(false);

    const strip = panel()!.querySelector(".strip-row");
    expect(last(strip).getAttribute("aria-label")).toBe("Hide tabs");
    last(strip).click();
    await until(() => expect(panel()).toBeNull());
    expect(last(head()).getAttribute("aria-label")).toBe("Show tabs");
  });
});
