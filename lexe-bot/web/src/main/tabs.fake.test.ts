// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import BlockView from "../chat/BlockView.svelte";
import { chatPath, navigate } from "../lib/router.svelte";
import { startFake } from "../test/fake";
import { render } from "../test/mount.svelte";
import SidePane from "./SidePane.svelte";

type HappyDom = {
  happyDOM: { setViewport(viewport: { width: number }): void };
};
const { happyDOM } = window as unknown as HappyDom;
const originalWidth = window.innerWidth;

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });

afterEach(() => {
  happyDOM.setViewport({ width: originalWidth });
});

/** The fake's chat whose reply links three files and a folder, open. */
async function openLinks() {
  const { views, dispatch } = await startFake("files_linked");
  await until(() => expect(views.session?.kind).toBe("ready"));
  await until(() => expect(views.chats.length).toBeGreaterThan(0));
  const chat = views.chats.find((c) => c.title === "What we have on Acme")!;
  dispatch({ kind: "open_chat", chat: chat.id });
  const reply = () =>
    views.blocks.items.findLast((b) => b.content.kind === "assistant");
  await until(() => {
    expect(views.chat?.id).toBe(chat.id);
    expect(reply()).toBeDefined();
  });
  return { chat: chat.id, reply: reply()! };
}

describe("the panel's tabs, on the fake", () => {
  it("opens a linked file or folder in a tab, or brings its tab forward", {
    timeout: 30_000,
  }, async () => {
    const { chat, reply } = await openLinks();
    happyDOM.setViewport({ width: 1440 });
    navigate(chatPath(chat));
    const panel = render(SidePane, {});
    const shown = render(BlockView, {
      block: reply,
      chat,
      running: false,
      endsTurn: true,
      effectsAfter: () => [],
      effectsAfterMessage: () => [],
    });
    // Each tab's name, the one shown starred.
    const tabs = () =>
      [...panel.target.querySelectorAll("[role=tab]")].map(
        (tab) =>
          `${tab.textContent?.trim()}${tab.getAttribute("aria-selected") === "true" ? "*" : ""}`,
      );

    // A file opens at itself, a folder at its entries, each in a tab.
    shown.click("The brief");
    expect(tabs()).toEqual(["brief.md*"]);
    await until(() => expect(panel.text()).toContain("Acme Robotics"));
    shown.click("the Acme folder");
    expect(tabs()).toEqual(["brief.md", "acme*"]);
    await until(() => expect(panel.text()).toContain("log.md"));

    // The file's tab comes forward again.
    shown.click("The brief");
    expect(tabs()).toEqual(["brief.md*", "acme"]);

    // A modified click is the browser's, and opens no tab.
    const modified = new MouseEvent("click", {
      cancelable: true,
      metaKey: true,
    });
    shown.control("Your notes").dispatchEvent(modified);
    flushSync();
    expect(modified.defaultPrevented).toBe(false);
    expect(tabs()).toEqual(["brief.md*", "acme"]);
  });
});
