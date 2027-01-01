/**
 * A long chat of made-up blocks, and a reply that streams into it, for
 * measuring the chat's list. Development only.
 */

import type { Block, Inline, MdBlock } from "../../wasm/lexe_bot_wasm.js";

const WORDS = (
  "the agent reads your notes and writes a summary of what it found in " +
  "each file then it asks before it saves anything to disk so you can " +
  "check its work the computer sleeps when nobody needs it and wakes in " +
  "a few seconds when you start typing a message"
).split(" ");

/** A deterministic stream of numbers, so that runs compare. */
function random(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state * 1103515245 + 12345) % 2147483648;
    return state / 2147483648;
  };
}

function sentence(next: () => number, words: number): string {
  const picked = Array.from(
    { length: words },
    () => WORDS[Math.floor(next() * WORDS.length)],
  );
  const text = picked.join(" ");
  return `${text[0].toUpperCase()}${text.slice(1)}.`;
}

function paragraph(next: () => number): MdBlock {
  const inlines: Inline[] = [
    { kind: "text", text: `${sentence(next, 8 + Math.floor(next() * 20))} ` },
    { kind: "strong", inlines: [{ kind: "text", text: "Bold words" }] },
    {
      kind: "text",
      text: ` and ${sentence(next, 6 + Math.floor(next() * 30))}`,
    },
  ];
  return { kind: "paragraph", inlines };
}

function markdown(next: () => number): MdBlock[] {
  const blocks: MdBlock[] = [paragraph(next)];
  const roll = next();
  if (roll < 0.3) {
    blocks.push({
      kind: "code",
      lang: "rust",
      text: Array.from(
        { length: 3 + Math.floor(next() * 12) },
        (_, i) => `let line_${i} = compute(${i}); // ${sentence(next, 4)}`,
      ).join("\n"),
    });
  } else if (roll < 0.55) {
    blocks.push({
      kind: "list",
      start: null,
      items: Array.from({ length: 2 + Math.floor(next() * 5) }, () => ({
        checked: null,
        marker: null,
        blocks: [paragraph(next)],
      })),
    });
  } else if (roll < 0.65) {
    const cell = (text: string): Inline[] => [{ kind: "text", text }];
    blocks.push({
      kind: "table",
      align: ["left", "right"],
      head: [cell("File"), cell("Size")],
      rows: Array.from({ length: 3 + Math.floor(next() * 4) }, (_, i) => [
        cell(`notes-${i}.md`),
        cell(`${Math.floor(next() * 9000)} B`),
      ]),
    });
  }
  if (next() < 0.5) blocks.push(paragraph(next));
  return blocks;
}

/** `count` blocks: turns of a user message, reasoning, a call and a reply. */
export function generateBlocks(count: number, seed = 1): Block[] {
  const next = random(seed);
  const blocks: Block[] = [];
  for (let i = 0; blocks.length < count; i++) {
    const node = i.toString(16).padStart(8, "0");
    const text = sentence(next, 4 + Math.floor(next() * 24));
    blocks.push({
      key: `u${node}`,
      at: i,
      content: {
        kind: "user",
        node: `u${node}`,
        text,
        shown: [{ kind: "paragraph", inlines: [{ kind: "text", text }] }],
        attachments: [],
        mine: true,
        routine: null,
        continues: false,
        branches: null,
        cost: null,
      },
    });
    if (next() < 0.4) {
      blocks.push({
        key: `r${node}`,
        at: i,
        content: {
          kind: "reasoning",
          node: `r${node}`,
          markdown: [paragraph(next)],
          streaming: false,
          branches: null,
        },
      });
    }
    if (next() < 0.35) {
      blocks.push({
        key: `t${node}`,
        at: i,
        content: {
          kind: "tool_call",
          node: `t${node}`,
          name: "shell",
          title: { action: "Ran", detail: `ls -la ~/notes/${i}` },
          repeats: null,
          input: JSON.stringify({ command: `ls -la ~/notes/${i}` }),
          status: "done",
          exit_code: null,
          working_since: null,
          output: [
            {
              kind: "text",
              text: Array.from(
                { length: 1 + Math.floor(next() * 20) },
                (_, j) => `-rw-r--r--  1 agent  staff  ${j * 97} notes-${j}.md`,
              ).join("\n"),
            },
          ],
          effects: [],
          watch: false,
          branches: null,
        },
      });
    }
    blocks.push({
      key: `a${node}`,
      at: i,
      content: {
        kind: "assistant",
        node: `a${node}`,
        markdown: markdown(next),
        streaming: false,
        model: "deepseek-v4.1-flash",
        branches: null,
      },
    });
  }
  return blocks.slice(0, count);
}

/**
 * A reply that grows a few words at a time, as a model streams: each call
 * gives the whole block so far, as the core does.
 */
export function streamingReply(key: string, seed = 7): () => Block {
  const next = random(seed);
  const markdown: MdBlock[] = [{ kind: "paragraph", inlines: [] }];
  return () => {
    const last = markdown[markdown.length - 1];
    if (last.kind === "paragraph" && last.inlines.length > 40) {
      markdown.push(
        next() < 0.25
          ? { kind: "code", lang: "sh", text: "echo streaming\nls -la\n" }
          : { kind: "paragraph", inlines: [] },
      );
    } else if (last.kind === "paragraph") {
      // A new object, as each update's block is.
      markdown[markdown.length - 1] = {
        kind: "paragraph",
        inlines: [
          ...last.inlines,
          { kind: "text", text: `${sentence(next, 3).slice(0, -1)} ` },
        ],
      };
    } else {
      markdown.push({ kind: "paragraph", inlines: [] });
    }
    return {
      key,
      at: null,
      content: {
        kind: "assistant",
        node: key,
        markdown: [...markdown],
        streaming: true,
        model: "",
        branches: null,
      },
    };
  };
}
