// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";
import type { BlockContent, MdBlock } from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";
import { expanded } from "./expanded.svelte";
import Reply from "./Reply.svelte";

const reply = (
  model: string,
): Extract<BlockContent, { kind: "assistant" }> => ({
  kind: "assistant",
  node: "n1",
  markdown: [],
  streaming: false,
  model,
  branches: null,
});

const show = (model: string) =>
  render(Reply, {
    chat: "c1",
    content: reply(model),
    running: false,
    endsTurn: true,
    effectsAfter: () => [],
  });

afterEach(() => {
  views.models = [];
  expanded.clear();
});

describe("the model under a reply", () => {
  it("is named as the model picker names it", () => {
    views.models = [
      {
        id: "deepseek-v4-1-flash",
        name: "DeepSeek V4.1 Flash",
        default: true,
        relative_cost: null,
        price: null,
        sees_images: true,
      },
    ];
    const { target } = show("deepseek-v4-1-flash");
    expect(target.querySelector(".model")?.textContent).toBe(
      "DeepSeek V4.1 Flash",
    );
  });

  it("is its id, where the provider's list lacks it", () => {
    views.models = [
      {
        id: "glm-5.3",
        name: "GLM 5.3",
        default: true,
        relative_cost: null,
        price: null,
        sees_images: false,
      },
    ];
    const { target } = show("deepseek-v4-1-flash");
    expect(target.querySelector(".model")?.textContent).toBe(
      "deepseek-v4-1-flash",
    );
  });
});

describe("a line the model wrote", () => {
  const counted: MdBlock[] = [
    {
      kind: "paragraph",
      inlines: [
        { kind: "text", text: "1" },
        { kind: "soft_break" },
        { kind: "text", text: "2" },
        { kind: "soft_break" },
        { kind: "text", text: "3" },
      ],
    },
  ];
  /** The line breaks in each paragraph of `target`'s markdown. */
  const breaks = (target: Element) =>
    [...target.querySelectorAll(".md p")].map(
      (p) => p.querySelectorAll("br").length,
    );

  it("is a line of its own in a reply", () => {
    const { target } = render(Reply, {
      chat: "c1",
      content: { ...reply("m"), markdown: counted },
      running: false,
      endsTurn: true,
      effectsAfter: () => [],
    });
    expect(breaks(target)).toEqual([2]);
  });

  it("is a line of its own in reasoning and a summary", () => {
    const contents: BlockContent[] = [
      {
        kind: "reasoning",
        node: "n1",
        markdown: counted,
        streaming: false,
        branches: null,
      },
      { kind: "summary", node: "n2", markdown: counted },
    ];
    for (const content of contents) {
      expanded.set(content.kind, true);
      const { target } = render(BlockView, {
        block: { key: content.kind, at: null, content },
        chat: "c1",
        running: false,
        endsTurn: false,
        effectsAfter: () => [],
      });
      expect(breaks(target)).toEqual([2]);
    }
  });
});
