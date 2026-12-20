// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type { Block } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";

describe("a turn that shows only a thought", () => {
  it("shows its versions under the thought", () => {
    const block: Block = {
      key: "n1-reasoning",
      at: 2,
      content: {
        kind: "reasoning",
        node: "n1",
        markdown: [],
        streaming: false,
        branches: { index: 1, count: 2, previous: "n0", next: null },
      },
    };
    const { target } = render(BlockView, {
      block,
      chat: "c1",
      running: false,
      endsTurn: true,
      effectsAfter: () => [],
      effectsAfterMessage: () => [],
    });
    const versions = target.querySelector(".block.reasoning > .branches");
    const words = versions?.textContent?.replace(/\s+/g, " ").trim();
    expect(words).toBe("Version 2 / 2");
    const previous = versions?.querySelector<HTMLButtonElement>(
      "[aria-label='Previous version']",
    );
    expect(previous?.disabled).toBe(false);
  });
});
