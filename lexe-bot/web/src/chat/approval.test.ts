// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Block, BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { announceChanges, live } from "../lib/announce.svelte";
import { render } from "../test/mount.svelte";
import Approval from "./Approval.svelte";

type Asks = Extract<BlockContent, { kind: "approval" }>;

const WHY =
  "This computer runs commands outside a sandbox, so the agent asks first.";
const ASKED = { kind: "asked", signed: false } as const;
/** What a move of an event will do, as its tool says. */
const PREVIEW = [
  "“Project sync”, Fri, Dec 18, 2026, 3:00 PM",
  "Moves the event to Mon, Dec 21, 2026, 3:00 – 3:30 PM; Invites " +
    "dee@example.com",
  "Emails the 3 guests: amy@example.com, bo@example.com, dee@example.com",
];

/**
 * A `shell` call's approval, in `state`, saying `why` it asks, and what the
 * call will do in the lines of `preview`.
 */
const approval = (
  state: Asks["state"],
  why: string | null = WHY,
  preview: string[] = [],
): Asks => ({
  kind: "approval",
  call: "c1",
  name: "shell",
  title: { action: "Running", detail: "ls" },
  input: JSON.stringify({ command: "ls" }),
  preview,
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

  it("says what the call will do, a line each, until it is answered", () => {
    for (const state of [ASKED, { kind: "answering", allow: true } as const]) {
      const { lines, text, set } = render(Approval, {
        chat: "c",
        content: approval(state, WHY, PREVIEW),
      });
      // Under the question and why, above the input.
      expect(lines().slice(0, 4)).toEqual([WHY, ...PREVIEW]);
      const shown = text();
      expect(shown.indexOf(PREVIEW[2])).toBeLessThan(shown.indexOf("$ ls"));

      const answered = { kind: "answered", allow: true, by: null } as const;
      set({ content: approval(answered, WHY, PREVIEW) });
      expect(text()).toBe("Allowed: Running ls");
    }
  });

  it("adds nothing where the tool says nothing more", () => {
    const { target, text } = render(Approval, {
      chat: "c",
      content: approval(ASKED),
    });
    expect(text()).toBe(`Allow: Running ls ${WHY} $ ls Deny Allow`);
    const parts = [...(target.querySelector("section")?.children ?? [])];
    const tags = parts.map((part) => part.tagName);
    expect(tags).toEqual(["HEADER", "P", "DIV", "DIV"]);
  });

  it("shows each line as the text it is", () => {
    const said = ["<b>Sync</b> &amp;", "[Sync](https://evil.example) *now*"];
    const { target, lines } = render(Approval, {
      chat: "c",
      content: approval(ASKED, null, said),
    });
    expect(lines()).toEqual(said);
    expect(target.querySelector("b, a, em")).toBe(null);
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
      `The agent asks first: Running ls. ${WHY} Choose Allow or Deny.`,
    );
    expect(said(null)).toBe(
      "The agent asks first: Running ls. Choose Allow or Deny.",
    );
  });
});
