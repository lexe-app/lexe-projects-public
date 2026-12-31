/**
 * The open chat's blocks, kept as the core streams them: a `blocks` update
 * holds only the blocks that are new or changed, and every key if the order
 * changed; a chat that opens starts with none.
 */

import type { Block, CostView, Update } from "../../wasm/lexe_bot_wasm.js";

export type BlocksUpdate = Extract<Update, { kind: "blocks" }>;

export interface BlockList {
  /** The chat they are of, or null for none. */
  chat: string | null;
  items: readonly Block[];
}

export const SHARE_DOCUMENT = "share_document";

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
 * The index of the chat's last reply, whose actions always show; -1 if a
 * message follows it, or there is none.
 */
export function lastReplyAt(items: readonly Block[]): number {
  for (let i = items.length - 1; i >= 0; i--) {
    const kind = items[i].content.kind;
    if (kind === "assistant") return i;
    if (kind === "user" || kind === "pending_send") return -1;
  }
  return -1;
}

/**
 * Whether block `index` is the last reply of a turn that ended cut off. Its
 * actions stay shown once the chat goes on, as they hold what the turn cost.
 */
export function endsCutTurn(items: readonly Block[], index: number): boolean {
  if (items[index].content.kind !== "assistant") return false;
  for (let i = index + 1; i < items.length; i++) {
    const { content } = items[i];
    if (content.kind === "turn_end") return content.outcome.kind === "cut";
    if (
      content.kind === "assistant" ||
      content.kind === "user" ||
      content.kind === "pending_send"
    ) {
      return false;
    }
  }
  return false;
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
 * The index of the message that began block `index`'s turn: the last message
 * before it, or -1 if none shows.
 */
export function turnMessageAt(items: readonly Block[], index: number): number {
  for (let i = index - 1; i >= 0; i--) {
    if (items[i].content.kind === "user") return i;
  }
  return -1;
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
  const content = items[turnMessageAt(items, index)]?.content;
  return content?.kind === "user" ? content.node : null;
}

/** What the agent did after block `index` that can't be taken back. */
export function effectsAfter(items: readonly Block[], index: number): string[] {
  return items.slice(index + 1).flatMap(({ content }) => {
    if (content.kind === "tool_call") return content.effects.map((e) => e.what);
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
 * keeps its block, as does one whose call isn't in the list, and its call,
 * which waits for it, gives way to it.
 */
export function foldApprovals(items: readonly Block[]): {
  items: readonly Block[];
  answers: Map<string, Answer>;
} {
  const calls = new Set<string>();
  const asked = new Set<string>();
  const answers = new Map<string, Answer>();
  for (const { at, content } of items) {
    if (content.kind === "tool_call") calls.add(content.node);
    if (content.kind !== "approval") continue;
    if (content.state.kind === "answered") {
      const { allow, by } = content.state;
      answers.set(content.call, { allow, at, by });
    } else {
      asked.add(content.call);
    }
  }
  for (const call of answers.keys()) {
    if (!calls.has(call)) answers.delete(call);
  }
  if (!answers.size && !asked.size) return { items, answers };

  const folded = items.filter(({ content }) => {
    if (content.kind === "tool_call") {
      return !(content.status === "waiting" && asked.has(content.node));
    }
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

/**
 * A turn's calls, with the thoughts among them, which show as one line until
 * it is opened: how many calls, how many of them failed, and once the turn is
 * over, what its request cost. Its key is its first block's, with `-steps`,
 * so that it keeps it as the turn runs on and ends.
 */
export interface Steps {
  key: string;
  rows: (Line | Stack)[];
  calls: number;
  failed: number;
  cost: CostView | null;
}

/** The fewest calls a running turn makes before its steps fold. */
export const FEWEST_RUNNING_STEPS = 4;

/**
 * `rows` with each turn's steps folded into one `Steps` row: a finished
 * turn's calls and thoughts from its first to its last, and a running turn's
 * but the newest, once it has made `FEWEST_RUNNING_STEPS` calls. They fold
 * in the last's place, just above the reply or the turn's end that follows
 * them, and the other blocks among them, such as an effect or an earlier
 * reply, keep theirs. A call that waits for the user is not a step. A turn is
 * finished once a sent message follows it, once a message waiting to be sent
 * follows its end's block, or once nothing runs, and its steps then hold its
 * message's figure.
 */
export function foldSteps(
  rows: readonly (Line | Stack)[],
  running: boolean,
): (Line | Stack | Steps)[] {
  const folded: (Line | Stack | Steps)[] = [];
  let turn: (Line | Stack)[] = [];
  let cost: CostView | null = null;
  for (const row of rows) {
    const content = "block" in row ? row.block.content : null;
    if (content?.kind !== "user" && content?.kind !== "pending_send") {
      turn.push(row);
      continue;
    }
    const finished = content.kind === "user" || !running || turn.some(isEnd);
    folded.push(...(finished ? foldTurn(turn, cost) : foldRunning(turn)), row);
    cost = content.kind === "user" ? content.cost : null;
    turn = [];
  }
  folded.push(...(running ? foldRunning(turn) : foldTurn(turn, cost)));
  return folded;
}

/**
 * A running turn's rows, its steps but the newest folded once it has made
 * `FEWEST_RUNNING_STEPS` calls.
 */
function foldRunning(turn: (Line | Stack)[]): (Line | Stack | Steps)[] {
  const calls = turn.filter(isStep).flatMap(callsOf).length;
  if (calls < FEWEST_RUNNING_STEPS) return turn;
  const newest = turn.findLastIndex(isStep);
  return [...foldTurn(turn.slice(0, newest), null), ...turn.slice(newest)];
}

/**
 * A finished turn's rows, its steps folded if it made a call, with `cost`,
 * what its request cost.
 */
function foldTurn(
  turn: (Line | Stack)[],
  cost: CostView | null,
): (Line | Stack | Steps)[] {
  const first = turn.findIndex(isStep);
  const end = turn.findLastIndex(isStep) + 1;
  const span = turn.slice(first, end);
  const steps = span.filter(isStep);
  const calls = steps.flatMap(callsOf);
  if (!calls.length) return turn;
  const firstBlock =
    "block" in steps[0] ? steps[0].block : steps[0].lines[0].block;
  const fold: Steps = {
    key: `${firstBlock.key}-steps`,
    rows: steps,
    calls: calls.length,
    failed: calls.filter((call) => call.status === "failed").length,
    cost,
  };
  return [
    ...turn.slice(0, first),
    ...span.filter((row) => !isStep(row)),
    fold,
    ...turn.slice(end),
  ];
}

/**
 * The figure of each finished request whose turn has no steps, by the key of
 * the block that shows it: its last reply, in its actions, or, for a turn cut
 * off before any reply, its end. A turn's steps show their own.
 */
export function replyCosts(
  rows: readonly (Line | Stack | Steps)[],
): Map<string, CostView> {
  const costs = new Map<string, CostView>();
  let cost: CostView | null = null;
  let reply: string | null = null;
  let cut: string | null = null;
  const end = () => {
    const shows = reply ?? cut;
    if (cost && shows) costs.set(shows, cost);
  };
  for (const row of rows) {
    if ("rows" in row) cost = null;
    if (!("block" in row)) continue;
    const { content, key } = row.block;
    if (content.kind === "user" || content.kind === "pending_send") {
      end();
      cost = content.kind === "user" ? content.cost : null;
      reply = null;
      cut = null;
    } else if (content.kind === "assistant") {
      reply = key;
    } else if (content.kind === "turn_end" && content.outcome.kind === "cut") {
      cut = key;
    }
  }
  end();
  return costs;
}

/**
 * Whether `block` has nothing to show, and so no row: a message that a turn's
 * Continue sent for the user, unless it has versions to move between, or, not
 * yet in the chat, `waits` for something that it says (`continueWait`).
 */
export function showsNothing({ content }: Block, waits: boolean): boolean {
  if (content.kind === "user") return content.continues && !content.branches;
  return content.kind === "pending_send" && content.continues && !waits;
}

/**
 * The key to find block `key`'s place among `rows` by: its own, or for one
 * that `showsNothing`, that of the row after it, or before it at the end.
 */
export function placeOf(
  rows: readonly (Line | Stack | Steps)[],
  key: string,
  waits: boolean,
): string {
  const shows = (row: Line | Stack | Steps) =>
    !("block" in row && showsNothing(row.block, waits));
  const at = rows.findIndex((row) => "block" in row && row.block.key === key);
  if (at < 0 || shows(rows[at])) return key;
  const near = rows.slice(at).find(shows) ?? rows.slice(0, at).findLast(shows);
  if (!near) return key;
  return "block" in near ? near.block.key : near.key;
}

/**
 * The rows among `rows` that hold block `key`, outermost first: a stack, or a
 * turn's steps and any stack in them. None if the block is a row of its own.
 */
export function holders(
  rows: readonly (Line | Stack | Steps)[],
  key: string,
): (Stack | Steps)[] {
  for (const row of rows) {
    if ("block" in row) continue;
    if ("lines" in row) {
      if (row.lines.some(({ block }) => block.key === key)) return [row];
      continue;
    }
    const inner = holders(row.rows, key);
    const own = row.rows.some((r) => "block" in r && r.block.key === key);
    if (own || inner.length) return [row, ...inner];
  }
  return [];
}

/** Whether `row` is a turn's end. */
function isEnd(row: Line | Stack): boolean {
  return "block" in row && row.block.content.kind === "turn_end";
}

/** Whether `row` folds into its turn's steps. */
function isStep(row: Line | Stack): boolean {
  if (!("block" in row)) return true;
  const content = row.block.content;
  // A call that did something for good stays out, as an effect does.
  if (content.kind === "tool_call") {
    // Keep Copy link in reach once the turn finishes.
    return (
      content.status !== "waiting" &&
      content.name !== SHARE_DOCUMENT &&
      !content.effects.length
    );
  }
  return content.kind === "reasoning";
}

type Call = Extract<Block["content"], { kind: "tool_call" }>;

/** The calls `row` shows. */
function callsOf(row: Line | Stack): Call[] {
  return ("block" in row ? [row] : row.lines).flatMap(({ block }) =>
    block.content.kind === "tool_call" ? [block.content] : [],
  );
}
