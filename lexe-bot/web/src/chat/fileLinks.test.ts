// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type {
  BlockContent,
  ChatView,
  MdBlock,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { filesPath, router } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import SidePane from "../main/SidePane.svelte";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";
import { expanded } from "./expanded.svelte";

const notes: ChatView = {
  id: "c",
  home: "h",
  title: "Notes",
  model: null,
  run: "idle",
  model_quiet: false,
  cost: null,
  waiting_since: null,
  pending: false,
  held: true,
  browser: false,
  bot: null,
  level: null,
};

const markdown: MdBlock[] = [
  {
    kind: "paragraph",
    inlines: [
      {
        kind: "file",
        path: "~/notes/trip.md",
        folder: false,
        inlines: [{ kind: "text", text: "trip.md" }],
      },
    ],
  },
];

function show(content: BlockContent) {
  return render(BlockView, {
    block: { key: "ab12", at: 0, content },
    chat: "c",
    running: false,
    endsTurn: false,
    effectsAfter: () => [],
    effectsAfterMessage: () => [],
  });
}

afterEach(() => {
  views.chat = null;
  views.session = null;
  expanded.clear();
});

describe("a file's link in a chat", () => {
  const file = filesPath("h", "~/notes", "~/notes/trip.md");

  it("opens Files on the chat's home, as opened from its block", () => {
    views.chat = notes;
    const blocks: BlockContent[] = [
      {
        kind: "assistant",
        node: "n",
        markdown,
        streaming: false,
        model: "m",
        branches: null,
      },
      {
        kind: "reasoning",
        node: "n",
        markdown,
        streaming: false,
        branches: null,
      },
      { kind: "summary", node: "n", markdown },
    ];
    // The reasoning and the summary are opened first.
    expanded.set("ab12", true);
    for (const content of blocks) {
      router.path = "/";
      const { control, click } = show(content);
      expect(control("trip.md").getAttribute("href")).toBe(file);
      click("trip.md");
      expect(router.path + router.search, content.kind).toBe(file);
      expect(router.back, content.kind).toBe("/chat/c#ab12");
      document.body.replaceChildren();
      history.replaceState(null, "", "/");
    }
  });

  it("keeps its DOM as the reply streams", () => {
    views.chat = notes;
    const streamed = (text: string): BlockContent => ({
      kind: "assistant",
      node: "n",
      markdown: [
        ...markdown,
        { kind: "paragraph", inlines: [{ kind: "text", text }] },
      ],
      streaming: false,
      model: "m",
      branches: null,
    });
    const { control, set } = show(streamed("a"));
    const link = control("trip.md");
    set({ block: { key: "ab12", at: 0, content: streamed("a b") } });
    expect(control("trip.md")).toBe(link);
  });

  it("opens a page in a tab beside the chat, but in Files with a modifier", () => {
    views.chat = notes;
    views.session = { kind: "ready", account: { number: "1" } } as SessionView;
    render(SidePane, {});
    router.path = "/chat/c";
    const page = "~/notes/deck.html";
    const reply: BlockContent = {
      kind: "assistant",
      node: "n",
      markdown: [
        {
          kind: "paragraph",
          inlines: [{ kind: "file", path: page, folder: false, inlines: [] }],
        },
      ],
      streaming: false,
      model: "m",
      branches: null,
    };
    const { control } = show(reply);
    const link = control(page);
    expect(link.getAttribute("href")).toBe(filesPath("h", "~/notes", page));
    const dialog = () => document.querySelector("dialog.page-dialog");

    for (const press of [
      { ctrlKey: true },
      { metaKey: true },
      { shiftKey: true },
      { altKey: true },
      { button: 1 },
    ]) {
      const click = new MouseEvent("click", { cancelable: true, ...press });
      link.dispatchEvent(click);
      expect(click.defaultPrevented, JSON.stringify(press)).toBe(false);
      expect(dialog()).toBeNull();
    }
    expect(router.path).toBe("/chat/c");

    link.click();
    flushSync();
    const tab = dialog()?.querySelector("[role=tab][aria-selected=true]");
    expect(tab?.textContent?.trim()).toBe("deck.html");
    expect(router.path).toBe("/chat/c");
  });
});
