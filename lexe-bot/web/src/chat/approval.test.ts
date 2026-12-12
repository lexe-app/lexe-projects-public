// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Block, BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { announceChanges, live } from "../lib/announce.svelte";
import { render } from "../test/mount.svelte";
import Approval from "./Approval.svelte";

type Asks = Extract<BlockContent, { kind: "approval" }>;

const WHY = "Asks first because this computer runs commands outside a sandbox.";
const ASKED = { kind: "asked", signed: false } as const;

/** A `shell` call's approval, in `state`, saying `why` it asks. */
const approval = (state: Asks["state"], why: string | null = WHY): Asks => ({
  kind: "approval",
  call: "c1",
  name: "shell",
  title: { action: "Running", detail: "ls" },
  input: JSON.stringify({ command: "ls" }),
  state,
  why,
});

afterEach(() => vi.useRealTimers());

describe("an approval's card", () => {
  it("says why it asks under its question, until it is answered", () => {
    const { target, text, set } = render(Approval, {
      chat: "c",
      content: approval(ASKED),
    });
    expect(text()).toBe(`Allow: Running ls ${WHY} $ ls Deny Allow`);
    const label = target.querySelector("section")?.getAttribute("aria-label");
    expect(label).toBe("Approval: Running ls");

    set({ content: approval({ kind: "answered", allow: true, by: null }) });
    expect(text()).toBe("Allowed: Running ls");
  });

  it("says no more where the mode or the tool has it ask", () => {
    const { text } = render(Approval, {
      chat: "c",
      content: approval(ASKED, null),
    });
    expect(text()).toBe("Allow: Running ls $ ls Deny Allow");
  });

  it("shows a list of texts one to a line", () => {
    const input = { to: ["ada@example.com"], attachments: ["a.pdf", "b.csv"] };
    const content = {
      ...approval(ASKED, null),
      name: "send_mail",
      input: JSON.stringify(input),
    };
    const { target } = render(Approval, { chat: "c", content });
    const shown = [...target.querySelectorAll("dd")].map(
      (dd) => dd.textContent,
    );
    expect(shown).toEqual(["ada@example.com", "a.pdf\nb.csv"]);
  });

  it("is read out with why", () => {
    vi.useFakeTimers();
    const said = (why: string | null) => {
      const shown: Block = { key: "a", at: null, content: approval(ASKED) };
      const block = { ...shown, key: "b", content: approval(ASKED, why) };
      const before = { chat: "c", items: [shown] };
      announceChanges(before, {
        kind: "blocks",
        chat: "c",
        keys: null,
        blocks: [block],
      });
      vi.runAllTimers();
      return live.message;
    };
    expect(said(WHY)).toBe(
      `The agent asks first: Running ls. ${WHY} Allow or deny it.`,
    );
    expect(said(null)).toBe(
      "The agent asks first: Running ls. Allow or deny it.",
    );
  });
});
