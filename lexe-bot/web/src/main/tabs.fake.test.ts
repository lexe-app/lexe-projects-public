// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Block } from "../../wasm/lexe_bot_wasm.js";
import BlockView from "../chat/BlockView.svelte";
import FilesTab from "../files/FilesTab.svelte";
import { chatPath, folderPlace, navigate } from "../lib/router.svelte";
import * as client from "../lib/views.svelte";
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
  vi.restoreAllMocks();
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
  return { views, chat: chat.id, home: chat.home, reply: reply()! };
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

  it("lists its folder again as a call that changes files ends in its chat", {
    timeout: 30_000,
  }, async () => {
    const { views, chat, home } = await openLinks();
    const place = folderPlace(home, "~/companies/acme");
    const asks = vi.spyOn(client, "dispatch");
    const lists = () =>
      asks.mock.calls.filter(([intent]) => intent.kind === "list_files");
    const shown = render(FilesTab, { chat, place, onmove: () => {} });
    await until(() => expect(shown.text()).toContain("brief.md"));
    // Once as it shows, whatever calls had ended.
    expect(lists()).toHaveLength(1);
    asks.mockClear();

    // The chat's call, ended again as a call of the tool `name`.
    const call = views.blocks.items.find(
      (b) => b.content.kind === "tool_call",
    )!;
    const end = (name: string, status = "done") => {
      const content = { ...call.content, name, status };
      const ended = { ...call, key: `${call.key}-${name}`, content } as Block;
      views.blocks = { ...views.blocks, items: [...views.blocks.items, ended] };
      flushSync();
    };
    end("read");
    end("edit", "running");
    expect(lists()).toEqual([]);
    end("write");
    expect(lists()).toEqual([
      [{ kind: "list_files", home, path: "~/companies/acme" }],
    ]);

    // A call that ends while the tab shows a file lists nothing.
    shown.set({ place: folderPlace(home, place.path, `${place.path}/log.md`) });
    asks.mockClear();
    end("shell");
    expect(lists()).toEqual([]);
  });
});
