// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import type {
  BlockContent,
  ChatView,
  ToolStatus,
} from "../../wasm/lexe_bot_wasm.js";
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

const words = (e: Element | null) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

afterEach(() => {
  views.chat = null;
});

/** The link of a call to `name`, in `status`, in the chat "Notes" on "h". */
function link(name: string, status: ToolStatus) {
  views.chat = notes;
  const content: Call = {
    kind: "tool_call",
    node: "n",
    name,
    title: { action: name, detail: null },
    repeats: null,
    input: "{}",
    status,
    exit_code: null,
    working_since: null,
    output: [],
    effects: [],
    watch: false,
    branches: null,
  };
  const { target } = render(ToolCall, { key: "k", chat: "c", content });
  return target.querySelector<HTMLAnchorElement>("a.open");
}

describe("a memory tool's call in a chat", () => {
  it("links to what the agent remembers once it ends, done or refused", () => {
    for (const name of [
      "remember",
      "edit_memory",
      "change_memory",
      "bump_memory",
      "forget_memory",
    ]) {
      for (const status of ["done", "failed"] as const) {
        const shown = link(name, status);
        expect(words(shown)).toBe("What your agent remembers");
        expect(shown?.getAttribute("href")).toBe(
          "/settings?detail=memory&action=memory-h",
        );
      }
      expect(link(name, "running")).toBeNull();
    }
  });
});
