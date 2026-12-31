// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import type {
  BlockContent,
  ChatView,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { filesPath, router } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import SidePane from "../main/SidePane.svelte";
import { render } from "../test/mount.svelte";
import ToolCall from "./ToolCall.svelte";

type Call = Extract<BlockContent, { kind: "tool_call" }>;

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

afterEach(() => {
  views.chat = null;
  views.session = null;
});

/** A finished write of the file at `path`. */
const write = (path: string): Call => ({
  kind: "tool_call",
  node: "n",
  name: "write",
  title: { action: "Wrote", detail: path },
  repeats: null,
  input: JSON.stringify({ path, content: "" }),
  status: "done",
  exit_code: null,
  working_since: null,
  output: [],
  effects: [],
  watch: false,
  branches: null,
});

describe("a write's call in a chat", () => {
  it("opens the file in Files, as opened from the call", () => {
    views.chat = notes;
    const { control, click } = render(ToolCall, {
      key: "ab12-call",
      chat: "c",
      content: write("notes/summary.md"),
    });
    const file = filesPath("h", "notes", "notes/summary.md");
    expect(control("Open in Files").getAttribute("href")).toBe(file);

    click("Open in Files");
    expect(router.path + router.search).toBe(file);
    expect(router.back).toBe("/chat/c#ab12-call");
  });

  it("opens a page in a tab beside the chat, but in Files with a modifier", () => {
    views.chat = notes;
    views.session = { kind: "ready", account: { number: "1" } } as SessionView;
    render(SidePane, {});
    router.path = "/chat/c";
    const { control, click } = render(ToolCall, {
      key: "ab12-call",
      chat: "c",
      content: write("notes/deck.html"),
    });
    const link = control("View page");
    const file = filesPath("h", "notes", "notes/deck.html");
    expect(link.getAttribute("href")).toBe(file);
    const dialog = () => document.querySelector("dialog.page-dialog");

    const modified = new MouseEvent("click", {
      cancelable: true,
      metaKey: true,
    });
    link.dispatchEvent(modified);
    expect(modified.defaultPrevented).toBe(false);
    expect(dialog()).toBeNull();

    click("View page");
    const tab = dialog()?.querySelector("[role=tab][aria-selected=true]");
    expect(tab?.textContent?.trim()).toBe("deck.html");
    expect(router.path).toBe("/chat/c");
  });
});
