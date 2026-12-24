// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Block } from "../../wasm/lexe_bot_wasm.js";
import { announceChanges, live } from "./announce.svelte";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("the live region", () => {
  it("says that a turn ended cut off, in the note's first sentence", () => {
    const thought: Block = {
      key: "t",
      at: 1,
      content: {
        kind: "reasoning",
        node: "t",
        markdown: [],
        streaming: false,
        branches: null,
      },
    };
    const end: Block = {
      key: "e",
      at: 2,
      content: { kind: "turn_end", outcome: { kind: "cut" }, branches: null },
    };
    announceChanges(
      { chat: "c", items: [thought] },
      { kind: "blocks", chat: "c", keys: ["t", "e"], blocks: [end] },
    );
    vi.runAllTimers();
    expect(live.message).toBe(
      "The model reached its reply limit before it finished.",
    );
  });
});
