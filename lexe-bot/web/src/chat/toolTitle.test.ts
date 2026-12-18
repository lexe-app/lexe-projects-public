// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { describe, expect, it } from "vitest";
import type {
  BlockContent,
  ToolStatus,
  ToolTitle,
} from "../../wasm/lexe_bot_wasm.js";
import type { Answer } from "../lib/blocks";
import { render } from "../test/mount.svelte";
import ToolCall from "./ToolCall.svelte";

type Call = Extract<BlockContent, { kind: "tool_call" }>;

/** A call titled `title`, in `status`, with `more` of its content. */
function shown(
  title: ToolTitle,
  status: ToolStatus = "done",
  more: Partial<Call> = {},
  answer?: Answer,
) {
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
    ...more,
  };
  return render(ToolCall, { key: "k", chat: "c", content, answer }).target;
}

/** The row of a call titled `title`, in `status`, with `more`. */
const row = (title: ToolTitle, status?: ToolStatus, more?: Partial<Call>) =>
  shown(title, status, more).querySelector(".toggle");

const RAN = { action: "Ran", detail: "ls" };

const words = (e: Element | null) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

describe("a tool call's row", () => {
  it("says what the call does, as its title says, and how far it is", () => {
    const ran = row({ action: "Ran", detail: "<b>ls</b>" });
    expect(words(ran)).toBe("Ran <b>ls</b> Done");
    // A detail from the model's input is text, never markup.
    expect(ran?.querySelector("b")).toBeNull();

    const waiting = row({ action: "Emailing", detail: null }, "waiting");
    expect(words(waiting)).toBe("Emailing Waiting for you");
  });

  it("marks only a denied call", () => {
    const allow = (allow: boolean): Answer => ({ allow, at: null, by: null });
    const allowed = shown(RAN, "done", {}, allow(true));
    expect(words(allowed.querySelector(".toggle"))).toBe("Ran ls Done");
    const denied = shown(RAN, "denied", {}, allow(false));
    expect(words(denied.querySelector(".toggle"))).toBe("Ran ls Denied");
  });

  it("says what it did for good when opened, and on its row if it failed", () => {
    const emailed = { action: "Emailed", detail: "a@x.io" };
    const sent = { what: "Sent a mail", detail: '{ "to": ["a@x.io"] }' };
    const done = shown(emailed, "done", { effects: [sent] });
    const toggle = done.querySelector<HTMLElement>(".toggle")!;
    expect(words(toggle)).toBe("Emailed a@x.io Done");
    toggle.click();
    flushSync();
    expect(words(done.querySelector(".effect p"))).toBe(
      "Sent a mail Going back won't undo this action",
    );
    expect(done.querySelector(".effect")?.textContent).toContain("a@x.io");

    const maybe = { what: "May have sent a mail", detail: "{}" };
    const emailing = { action: "Emailing", detail: "a@x.io" };
    const failed = row(emailing, "failed", { effects: [maybe] });
    expect(words(failed)).toMatch(/ May have sent a mail$/);
  });
});
