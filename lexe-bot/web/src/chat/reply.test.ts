// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { BlockContent, MdBlock } from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";
import { expanded } from "./expanded.svelte";
import Reply from "./Reply.svelte";

const copied = vi.hoisted(() => [] as string[]);
vi.mock("../ui/clipboard", () => ({
  copyWithToast: (text: string) => copied.push(text),
}));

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
    key: "k",
    chat: "c1",
    content: reply(model),
    running: false,
    endsTurn: true,
    effectsAfter: () => [],
  });

afterEach(() => {
  views.models = [];
  expanded.clear();
  copied.length = 0;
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
      key: "k",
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

describe("reporting a reply", () => {
  /** The labels of the actions under `target`'s reply, in order. */
  const actions = (target: Element) =>
    [...target.querySelectorAll(".actions button")].map((button) =>
      button.getAttribute("aria-label"),
    );
  /** Opens the dialog on reporting `target`'s reply. */
  const report = (target: Element) => {
    target.querySelector<HTMLElement>("[aria-label='Report reply']")!.click();
    flushSync();
    return target.querySelector("dialog")!;
  };

  it("is an action of a turn's last reply, after Fork", () => {
    expect(actions(show("m").target)).toEqual([
      "Copy reply",
      "Regenerate reply",
      "Fork chat from here",
      "Report reply",
    ]);
  });

  it("is no action of a reply mid-turn or streaming", () => {
    const shown = [
      { content: reply("m"), endsTurn: false },
      { content: { ...reply("m"), streaming: true }, endsTurn: true },
    ].map(({ content, endsTurn }) =>
      render(Reply, {
        key: "k",
        chat: "c1",
        content,
        running: false,
        endsTurn,
        effectsAfter: () => [],
      }),
    );
    for (const { target } of shown) expect(actions(target)).toEqual([]);
  });

  it("opens a dialog that says where to write", () => {
    const shown = show("m");
    const dialog = report(shown.target);
    expect(dialog.open).toBe(true);
    expect(dialog.querySelector("h2")?.textContent).toBe("Report this reply");
    expect(shown.lines()).toEqual([
      "Lexe can't read your chats, so we see a reply only if you send it " +
        "to us. To report one that is harmful or wrong, write to " +
        "support@lexe.bot and include what it said.",
    ]);
    expect(
      [...dialog.querySelectorAll("button, a")].map((e) =>
        e.textContent?.trim(),
      ),
    ).toEqual(["Close", "Copy address", "Write an email"]);
  });

  it("starts a mail to support that names only the reply's model", () => {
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
    const markdown: MdBlock[] = [
      { kind: "paragraph", inlines: [{ kind: "text", text: "Sail at noon." }] },
    ];
    const shown = render(Reply, {
      key: "k",
      chat: "c1",
      content: { ...reply("glm-5.3"), markdown },
      running: false,
      endsTurn: true,
      effectsAfter: () => [],
    });
    report(shown.target);

    const href = shown.control("Write an email").getAttribute("href")!;
    const url = new URL(href);
    const query = new URLSearchParams(url.search);
    expect(url.protocol).toBe("mailto:");
    expect(url.pathname).toBe("support@lexe.bot");
    expect([...query.keys()]).toEqual(["subject", "body"]);
    expect(query.get("subject")).toBe("Report a reply");
    expect(query.get("body")).toBe(
      "Model: GLM 5.3\r\n\r\nWhat the reply said, and what was wrong with it:",
    );
    // Spaces are %20, since a mail app reads "+" as a plus.
    expect(href).not.toContain("+");
    expect(decodeURIComponent(href)).not.toContain("noon");
  });

  it("copies the address, and closes by Close", () => {
    const shown = show("m");
    const dialog = report(shown.target);
    shown.click("Copy address");
    expect(copied).toEqual(["support@lexe.bot"]);
    expect(dialog.open).toBe(true);

    shown.click("Close");
    expect(shown.target.querySelector("dialog")).toBeNull();
  });
});
