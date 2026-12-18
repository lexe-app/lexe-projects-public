// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type {
  BlockContent,
  ToolStatus,
  ToolTitle,
} from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import ToolCall from "./ToolCall.svelte";

type Call = Extract<BlockContent, { kind: "tool_call" }>;

/** The row of a call titled `title`, in `status`. */
function row(title: ToolTitle, status: ToolStatus = "done") {
  const content: Call = {
    kind: "tool_call",
    node: "n",
    name: "shell",
    title,
    repeats: null,
    input: JSON.stringify({ command: "<b>ls</b>" }),
    status,
    exit_code: null,
    working_since: null,
    output: [],
    effects: [],
    watch: false,
    branches: null,
  };
  const { target } = render(ToolCall, { key: "k", chat: "c", content });
  return target.querySelector(".toggle");
}

const words = (e: Element | null) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

describe("a tool call's row", () => {
  it("says what the call does, as its title says, and how far it is", () => {
    const ran = row({ action: "Ran", detail: "<b>ls</b>" });
    expect(words(ran)).toBe("Ran <b>ls</b> Done");
    // A detail from the model's input is text, never markup.
    expect(ran?.querySelector("b")).toBeNull();

    const waiting = row({ action: "Sending a mail", detail: null }, "waiting");
    expect(words(waiting)).toBe("Sending a mail Waiting for you");
  });
});
