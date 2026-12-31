// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Block, BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";
import { expanded } from "./expanded.svelte";

const { copied } = vi.hoisted(() => ({ copied: [] as string[] }));
vi.mock("../lib/views.svelte", () => ({
  dispatch: () => {},
  onAccountGone: () => () => {},
  onChatGone: () => () => {},
  views: { chat: null, models: [], homes: [] },
}));
vi.mock("../ui/clipboard", () => ({
  copyWithToast: (text: string) => copied.push(text),
}));

const lines = (n: number) =>
  Array.from({ length: n }, (_, i) => `line ${i + 1}`).join("\n");

const user = (text: string): BlockContent => ({
  kind: "user",
  node: "n1",
  text,
  attachments: [],
  mine: true,
  routine: null,
  continues: false,
  branches: null,
  cost: null,
});

/** `content` as a chat's block, shown. */
function show(content: BlockContent) {
  const block: Block = { key: "k", at: null, content };
  const shown = render(BlockView, {
    block,
    chat: "c1",
    running: false,
    endsTurn: true,
    effectsAfter: () => [],
    effectsAfterMessage: () => [],
    turnMessage: null,
  });
  const bubble = () => shown.target.querySelector(".bubble")?.textContent;
  const labeled = (label: string) =>
    shown.target.querySelector<HTMLElement>(`[aria-label="${label}"]`)!;
  return { ...shown, bubble, labeled };
}

beforeEach(() => {
  copied.length = 0;
  expanded.clear();
});

describe("a person's message", () => {
  it("shows whole while short", () => {
    const shown = show(user(lines(40)));
    expect(shown.bubble()).toBe(lines(40));
    expect(shown.text()).not.toContain("Show all");
  });

  it("shows cut while long, all of it once open", () => {
    const text = lines(1_000);
    const shown = show(user(text));
    expect(shown.bubble()).toBe(lines(40));

    shown.click("Show all (1,000 lines)");
    expect(shown.bubble()).toBe(text);
    shown.click("Show less");
    expect(shown.bubble()).toBe(lines(40));
  });

  it("copies and edits all of it, cut or not", () => {
    const text = lines(1_000);
    const shown = show(user(text));
    shown.labeled("Copy message").click();
    expect(copied).toEqual([text]);
    shown.labeled("Edit message").click();
    flushSync();
    expect(shown.target.querySelector("textarea")?.value).toBe(text);
  });

  it("shows cut as it sends", () => {
    const text = "a".repeat(1_000_000);
    const shown = show({
      kind: "pending_send",
      text,
      attachments: [],
      continues: false,
    });
    expect(shown.bubble()).toBe("a".repeat(4_000));
    shown.click("Show all (1 line)");
    expect(shown.bubble()).toBe(text);
  });
});
