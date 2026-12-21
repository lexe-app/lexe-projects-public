// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import type { BlockContent, ChatView } from "../../wasm/lexe_bot_wasm.js";
import { filesPath, router } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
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
});

describe("a write's call in a chat", () => {
  it("opens the file in Files, as opened from the call", () => {
    views.chat = notes;
    const content: Call = {
      kind: "tool_call",
      node: "n",
      name: "write",
      title: { action: "Wrote", detail: "summary.md" },
      repeats: null,
      input: JSON.stringify({ path: "notes/summary.md", content: "" }),
      status: "done",
      exit_code: null,
      working_since: null,
      output: [],
      effects: [],
      watch: false,
      branches: null,
    };
    const { control, click } = render(ToolCall, {
      key: "ab12-call",
      chat: "c",
      content,
    });
    const file = filesPath("h", "notes", "notes/summary.md");
    expect(control("Open in Files").getAttribute("href")).toBe(file);

    click("Open in Files");
    expect(router.path + router.search).toBe(file);
    expect(router.back).toBe("/chat/c#ab12-call");
  });
});
