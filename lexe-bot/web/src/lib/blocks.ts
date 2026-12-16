/**
 * The open chat's blocks, kept as the core streams them: a `blocks` update
 * holds only the blocks that are new or changed, and every key if the order
 * changed; a chat that opens starts with none.
 */

import type { Block, Update } from "../../wasm/lexe_bot_wasm.js";

export type BlocksUpdate = Extract<Update, { kind: "blocks" }>;

export interface BlockList {
  /** The chat they are of, or null for none. */
  chat: string | null;
  items: readonly Block[];
}

export const NO_BLOCKS: BlockList = { chat: null, items: [] };

/** `list` once `chat` opens: the same, or an empty one for another chat. */
export function openChat(list: BlockList, chat: string | null): BlockList {
  return list.chat === chat ? list : { chat, items: [] };
}

/**
 * `list` with `update` applied. Each block it holds replaces the one with its
 * key; with `keys`, the blocks take their order and a block whose key is
 * missing is dropped. Another chat's blocks replace the list.
 */
export function applyBlocks(list: BlockList, update: BlocksUpdate): BlockList {
  const prior = update.chat === list.chat ? list.items : [];
  const changed = new Map(update.blocks.map((block) => [block.key, block]));

  if (update.keys) {
    const old = new Map(prior.map((block) => [block.key, block]));
    const items = update.keys.flatMap((key) => {
      const block = changed.get(key) ?? old.get(key);
      return block ? [block] : [];
    });
    return { chat: update.chat, items };
  }

  const items = prior.map((block) => {
    const next = changed.get(block.key);
    if (next) changed.delete(block.key);
    return next ?? block;
  });
  // A new block should come with the keys; if not, it goes last.
  items.push(...changed.values());
  return { chat: update.chat, items };
}

/**
 * Whether reply `index` is the last of its turn: no other reply follows it
 * before the next message.
 */
export function endsTurn(items: readonly Block[], index: number): boolean {
  for (let i = index + 1; i < items.length; i++) {
    const kind = items[i].content.kind;
    if (kind === "assistant") return false;
    if (kind === "user" || kind === "pending_send") return true;
  }
  return true;
}

/**
 * The key of the message to show at the top of the view once the version
 * that begins at node `node` shows: the message itself for an edit's
 * version, or the message above it for an answer's. Null until it shows.
 */
export function versionPlace(
  items: readonly Block[],
  node: string,
): string | null {
  const index = items.findIndex(({ content }) => {
    const of = "node" in content ? content.node : null;
    return (of ?? ("call" in content ? content.call : null)) === node;
  });
  for (let i = index; i >= 0; i--) {
    if (items[i].content.kind === "user") return items[i].key;
  }
  return null;
}

/**
 * The message to run the turn that ends at block `index` again from: the
 * turn's message, while the block ends the chat and the message shows.
 */
export function tryAgainFrom(
  items: readonly Block[],
  index: number,
): string | null {
  if (index !== items.length - 1) return null;
  for (let i = index - 1; i >= 0; i--) {
    const content = items[i].content;
    if (content.kind === "user") return content.node;
  }
  return null;
}

/** What the agent did after block `index` that can't be taken back. */
export function effectsAfter(items: readonly Block[], index: number): string[] {
  return items.slice(index + 1).flatMap((block) => {
    const content = block.content;
    return content.kind === "effect" ? [content.what] : [];
  });
}

/** An approval's answer, which its tool call shows once it is given. */
export interface Answer {
  allow: boolean;
  /** When it was given. */
  at: number | null;
  /** The device that gave it, if the core knows it. */
  by: string | null;
}

/**
 * `items` with each answered approval folded into its tool call: gone from
 * the list, and its answer kept by the call's node. An approval still asked
 * keeps its block, as does one whose call isn't in the list.
 */
export function foldApprovals(items: readonly Block[]): {
  items: readonly Block[];
  answers: Map<string, Answer>;
} {
  const calls = new Set<string>();
  const answers = new Map<string, Answer>();
  for (const { at, content } of items) {
    if (content.kind === "tool_call") calls.add(content.node);
    if (content.kind === "approval" && content.state.kind === "answered") {
      const { allow, by } = content.state;
      answers.set(content.call, { allow, at, by });
    }
  }
  for (const call of answers.keys()) {
    if (!calls.has(call)) answers.delete(call);
  }
  if (!answers.size) return { items, answers };

  const folded = items.filter(({ content }) => {
    const answered =
      content.kind === "approval" && content.state.kind === "answered";
    return !(answered && answers.has(content.call));
  });
  return { items: folded, answers };
}

/** A block, at its index in the blocks it is of. */
export interface Line {
  block: Block;
  at: number;
}

/**
 * Three or more calls in a row that did the same thing, with the thoughts
 * between them, which show as one line until it is opened. Its key is its
 * first call's, with `-stack`, so that it keeps it as the run grows.
 */
export interface Stack {
  key: string;
  lines: Line[];
}

/** The fewest calls in a row that fold into a stack. */
export const FEWEST_REPEATS = 3;

/**
 * `items` as lines, but with each run of calls that share their `repeats`,
 * and the thoughts between them, as one stack if it has
 * `FEWEST_REPEATS` calls. Any other block ends a run.
 */
export function foldRepeats(items: readonly Block[]): (Line | Stack)[] {
  const rows: (Line | Stack)[] = [];
  for (let at = 0; at < items.length; ) {
    const end = runEnd(items, at);
    const lines = items
      .slice(at, end)
      .map((block, i) => ({ block, at: at + i }));
    const calls = lines.filter(({ block }) => repeats(block) !== null);
    if (calls.length >= FEWEST_REPEATS) {
      rows.push({ key: `${items[at].key}-stack`, lines });
    } else {
      // Each call after the first would start a shorter run.
      rows.push(...lines);
    }
    at = end;
  }
  return rows;
}

/**
 * Where the run that starts at `start` ends: after its last call, as a
 * thought after it isn't of it. A block that starts none ends its own.
 */
function runEnd(items: readonly Block[], start: number): number {
  const same = repeats(items[start]);
  if (same === null) return start + 1;
  let end = start + 1;
  for (let i = end; i < items.length; i++) {
    if (items[i].content.kind === "reasoning") continue;
    if (repeats(items[i]) !== same) break;
    end = i + 1;
  }
  return end;
}

/** What a call shares with others that did the same thing, if it may fold. */
function repeats({ content }: Block): string | null {
  return content.kind === "tool_call" ? content.repeats : null;
}
