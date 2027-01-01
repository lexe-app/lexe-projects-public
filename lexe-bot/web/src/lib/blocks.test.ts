import { describe, expect, it } from "vitest";
import type {
  Block,
  CostView,
  ToolStatus,
  TurnOutcome,
} from "../../wasm/lexe_bot_wasm.js";
import { continueWait, SENDING, type SendWait } from "../chat/run";
import {
  applyBlocks,
  type BlockList,
  effectsAfter,
  endsCutTurn,
  endsTurn,
  foldApprovals,
  foldRepeats,
  foldSteps,
  holders,
  lastReplyAt,
  NO_BLOCKS,
  openChat,
  placeOf,
  replyCosts,
  showsNothing,
  tryAgainFrom,
  turnMessageAt,
} from "./blocks";

function user(key: string, text = key, cost: CostView | null = null): Block {
  return {
    key,
    at: 1,
    content: {
      kind: "user",
      node: key,
      text,
      shown: [{ kind: "paragraph", inlines: [{ kind: "text", text }] }],
      attachments: [],
      mine: true,
      routine: null,
      continues: false,
      branches: null,
      cost,
    },
  };
}

/** What the fake's research request costs. */
const COST: CostView = {
  credits: "167 credits",
  searches: 2,
  search_credits: "150",
  model_credits: "17",
};

const keysOf = (list: BlockList) => list.items.map((b) => b.key);
const textOf = (list: BlockList, key: string) => {
  const content = list.items.find((b) => b.key === key)?.content;
  return content?.kind === "user" ? content.text : undefined;
};

const chat = "aa";
const full = (keys: string[]) =>
  applyBlocks(openChat(NO_BLOCKS, chat), {
    kind: "blocks",
    chat,
    keys,
    blocks: keys.map((k) => user(k)),
  });

describe("applyBlocks", () => {
  it("takes a chat's first blocks in order", () => {
    expect(keysOf(full(["a", "b", "c"]))).toEqual(["a", "b", "c"]);
  });

  it("merges changed blocks in place, keeping the others", () => {
    const list = full(["a", "b", "c"]);
    const next = applyBlocks(list, {
      kind: "blocks",
      chat,
      keys: null,
      blocks: [user("b", "edited")],
    });
    expect(keysOf(next)).toEqual(["a", "b", "c"]);
    expect(textOf(next, "b")).toBe("edited");
    // Unchanged blocks are the same objects, so they don't rerender.
    expect(next.items[0]).toBe(list.items[0]);
    expect(next.items[2]).toBe(list.items[2]);
  });

  it("adds a new block where the keys put it", () => {
    const list = full(["a", "c"]);
    const next = applyBlocks(list, {
      kind: "blocks",
      chat,
      keys: ["a", "b", "c"],
      blocks: [user("b")],
    });
    expect(keysOf(next)).toEqual(["a", "b", "c"]);
  });

  it("reorders by the keys", () => {
    const list = full(["a", "b", "c"]);
    const next = applyBlocks(list, {
      kind: "blocks",
      chat,
      keys: ["c", "a", "b"],
      blocks: [],
    });
    expect(keysOf(next)).toEqual(["c", "a", "b"]);
    expect(next.items[0]).toBe(list.items[2]);
  });

  it("drops a block whose key is missing", () => {
    const list = full(["a", "pending", "b"]);
    const next = applyBlocks(list, {
      kind: "blocks",
      chat,
      keys: ["a", "b", "c"],
      blocks: [user("c")],
    });
    expect(keysOf(next)).toEqual(["a", "b", "c"]);
  });

  it("appends a new block that comes without the keys", () => {
    const next = applyBlocks(full(["a"]), {
      kind: "blocks",
      chat,
      keys: null,
      blocks: [user("b")],
    });
    expect(keysOf(next)).toEqual(["a", "b"]);
  });

  it("starts over for another chat's blocks", () => {
    const next = applyBlocks(full(["a", "b"]), {
      kind: "blocks",
      chat: "bb",
      keys: ["x"],
      blocks: [user("x")],
    });
    expect(next.chat).toBe("bb");
    expect(keysOf(next)).toEqual(["x"]);
  });
});

describe("openChat", () => {
  it("empties the list when another chat opens", () => {
    const list = full(["a", "b"]);
    expect(openChat(list, "bb")).toEqual({ chat: "bb", items: [] });
    expect(openChat(list, null)).toEqual({ chat: null, items: [] });
  });

  it("keeps the list when the same chat updates", () => {
    const list = full(["a", "b"]);
    expect(openChat(list, chat)).toBe(list);
  });

  it("then takes all of the new chat's blocks", () => {
    const switched = openChat(full(["a", "b"]), "bb");
    const next = applyBlocks(switched, {
      kind: "blocks",
      chat: "bb",
      keys: ["x", "y"],
      blocks: [user("x"), user("y")],
    });
    expect(keysOf(next)).toEqual(["x", "y"]);
  });
});

describe("a turn's blocks", () => {
  const reply = (key: string): Block => ({
    key,
    at: 1,
    content: {
      kind: "assistant",
      node: key,
      markdown: [],
      streaming: false,
      model: "m",
      branches: null,
    },
  });
  const effect = (key: string, what: string): Block => ({
    key,
    at: 1,
    content: { kind: "effect", node: key, what, detail: "{}" },
  });
  const items = [
    user("u1"),
    reply("r1"),
    effect("e1", "Sent an email"),
    reply("r2"),
    user("u2"),
    reply("r3"),
  ];

  it("ends at its last reply", () => {
    expect(endsTurn(items, 1)).toBe(false);
    expect(endsTurn(items, 3)).toBe(true);
    expect(endsTurn(items, 5)).toBe(true);
  });

  it("knows the chat's last reply, unless a message follows it", () => {
    expect(lastReplyAt(items)).toBe(5);
    expect(lastReplyAt([...items, effect("e2", "Paid")])).toBe(5);
    expect(lastReplyAt([...items, user("u3")])).toBe(-1);
    expect(lastReplyAt([])).toBe(-1);
  });

  it("names what the agent did after a block", () => {
    expect(effectsAfter(items, 0)).toEqual(["Sent an email"]);
    expect(effectsAfter(items, 3)).toEqual([]);
    const sent = { what: "Sent a mail", detail: "{}" };
    const mailed = call("m", { effects: [sent] }, null);
    expect(effectsAfter([user("u"), mailed, ...items], 0)).toEqual([
      "Sent a mail",
      "Sent an email",
    ]);
  });

  it("finds the message that began a block's turn", () => {
    expect(turnMessageAt(items, 3)).toBe(0);
    expect(turnMessageAt(items, 5)).toBe(4);
    expect(turnMessageAt(items, 0)).toBe(-1);
    // Running a reply's turn again leaves behind what came after its message.
    expect(effectsAfter(items, turnMessageAt(items, 3))).toEqual([
      "Sent an email",
    ]);
  });

  it("tries a turn again only while its end ends the chat", () => {
    const end: Block = {
      key: "end",
      at: null,
      content: {
        kind: "turn_end",
        outcome: { kind: "no_answer" },
        branches: null,
      },
    };
    expect(tryAgainFrom([user("u1"), end], 1)).toBe("u1");
    expect(tryAgainFrom([user("u1"), end, user("u2")], 1)).toBeNull();
  });
});

describe("foldApprovals", () => {
  const call = (node: string, status: ToolStatus = "done"): Block => ({
    key: node,
    at: 1,
    content: {
      kind: "tool_call",
      node,
      name: "write_file",
      title: { action: "Wrote", detail: null },
      repeats: null,
      input: "{}",
      status,
      exit_code: null,
      working_since: null,
      output: [],
      effects: [],
      watch: false,
      branches: null,
    },
  });
  const approval = (
    call: string,
    state: Extract<Block["content"], { kind: "approval" }>["state"],
  ): Block => ({
    key: `${call}-approval`,
    at: 7,
    content: {
      kind: "approval",
      call,
      name: "write_file",
      title: { action: "Writing", detail: null },
      input: "{}",
      preview: null,
      calls_connector: false,
      shows_input: false,
      state,
      why: null,
      always: false,
      always_asks: false,
    },
  });

  it("folds an answered approval into its call", () => {
    const items = [
      call("c1"),
      approval("c1", { kind: "answered", allow: true, by: "Laptop" }),
      call("c2"),
      approval("c2", { kind: "answered", allow: false, by: null }),
    ];
    const { items: shown, answers } = foldApprovals(items);
    expect(shown.map((b) => b.key)).toEqual(["c1", "c2"]);
    expect(answers.get("c1")).toEqual({ allow: true, at: 7, by: "Laptop" });
    expect(answers.get("c2")).toEqual({ allow: false, at: 7, by: null });
  });

  it(
    "keeps the card of an approval still asked or being answered, in its " +
      "waiting call's place",
    () => {
      const items = [
        call("c1", "waiting"),
        approval("c1", { kind: "asked", signed: false }),
        call("c2", "waiting"),
        approval("c2", { kind: "answering", allow: true }),
      ];
      const folded = foldApprovals(items);
      expect(folded.items.map((b) => b.key)).toEqual([
        "c1-approval",
        "c2-approval",
      ]);
      expect(folded.answers.size).toBe(0);
    },
  );

  it("keeps an answered approval whose call isn't shown", () => {
    const items = [
      approval("gone", { kind: "answered", allow: true, by: null }),
    ];
    const folded = foldApprovals(items);
    expect(folded.items).toBe(items);
    expect(folded.answers.size).toBe(0);
  });
});

type Call = Extract<Block["content"], { kind: "tool_call" }>;
/** A call that added an event, or that `repeats` something else. */
const call = (
  key: string,
  change: Partial<Call> = {},
  repeats: string | null = "Added an event",
): Block => ({
  key,
  at: 1,
  content: {
    kind: "tool_call",
    node: key,
    name: "create_event",
    title: { action: "Added an event", detail: key },
    repeats,
    input: "{}",
    status: "done",
    exit_code: null,
    working_since: null,
    output: [],
    effects: [],
    watch: false,
    branches: null,
    ...change,
  },
});
const thought = (key: string): Block => ({
  key,
  at: 1,
  content: {
    kind: "reasoning",
    node: key,
    markdown: [],
    streaming: false,
    branches: null,
  },
});
const reply = (key: string): Block => ({
  key,
  at: 1,
  content: {
    kind: "assistant",
    node: key,
    markdown: [],
    streaming: false,
    model: "",
    branches: null,
  },
});
/** The end of a turn cut off at the model's limit. */
const cutEnd = (key: string): Block => ({
  key,
  at: 1,
  content: { kind: "turn_end", outcome: { kind: "cut" }, branches: null },
});
const effect = (key: string): Block => ({
  key,
  at: 1,
  content: { kind: "effect", node: key, what: "Paid", detail: "{}" },
});
describe("foldRepeats", () => {
  /** Each row of `items`: a line's key, or a stack's lines' keys. */
  const rows = (items: Block[]) =>
    foldRepeats(items).map((row) =>
      "lines" in row ? row.lines.map((line) => line.block.key) : row.block.key,
    );

  it("leaves two calls that did the same thing, and folds three", () => {
    expect(rows([call("a"), call("b")])).toEqual(["a", "b"]);
    expect(rows([call("a"), call("b"), call("c")])).toEqual([["a", "b", "c"]]);
  });

  it("ends a run at a call that did another thing, or any other block", () => {
    const file = {
      kind: "file" as const,
      file: { hash: "h", name: "a.png", media_type: "image/png", size: 1 },
    };
    const ends = [
      call("x", {}, "Read"),
      call("x", { status: "failed" }, "\nAdding an event"),
      call("x", { output: [file] }, null),
      call("x", { status: "running" }, null),
      reply("x"),
      user("x"),
      effect("x"),
    ];
    for (const end of ends) {
      const items = [call("a"), call("b"), end, call("c"), call("d")];
      expect(rows([...items, call("e")])).toEqual([
        "a",
        "b",
        "x",
        ["c", "d", "e"],
      ]);
    }
  });

  it("folds calls that failed only with each other", () => {
    const failed = (key: string) =>
      call(key, { status: "failed" }, "\nAdding an event");
    const calls = [failed("a"), failed("b"), call("c"), call("d")];
    expect(rows(calls)).toEqual(["a", "b", "c", "d"]);
    expect(rows([...calls.slice(0, 2), failed("e")])).toEqual([
      ["a", "b", "e"],
    ]);
  });

  it("takes in the thoughts between a run's calls, and no others", () => {
    const items = [
      thought("t1"),
      call("a"),
      thought("t2"),
      call("b"),
      thought("t3"),
      call("c"),
      thought("t4"),
    ];
    expect(rows(items)).toEqual(["t1", ["a", "t2", "b", "t3", "c"], "t4"]);
    // Nor do they count to three.
    const two = [call("a"), thought("t1"), thought("t2"), call("b")];
    expect(rows(two)).toEqual(["a", "t1", "t2", "b"]);
  });

  it("keys a stack by its first call, which keeps its key as it grows", () => {
    const run = [reply("r"), call("a"), call("b"), call("c")];
    const stack = (items: Block[]) => foldRepeats(items)[1];
    expect(stack(run)).toMatchObject({ key: "a-stack" });
    expect(stack([...run, call("w", { status: "running" }, null)])).toEqual(
      stack(run),
    );
    expect(stack([...run, thought("t"), call("d")])).toMatchObject({
      key: "a-stack",
    });
  });

  it("gives each line its index in the blocks", () => {
    const items = [user("u"), call("a"), thought("t"), call("b"), call("c")];
    const [first, stack] = foldRepeats(items);
    expect(first).toEqual({ block: items[0], at: 0 });
    expect("lines" in stack && stack.lines.map((line) => line.at)).toEqual([
      1, 2, 3, 4,
    ]);
  });
});

describe("foldSteps", () => {
  const approval = (key: string, call: string): Block => ({
    key,
    at: 1,
    content: {
      kind: "approval",
      call,
      name: "send_email",
      title: { action: "Sent an email", detail: null },
      input: "{}",
      preview: null,
      calls_connector: false,
      shows_input: false,
      why: null,
      always: false,
      always_asks: false,
      state: { kind: "asked", signed: false },
    },
  });
  /** A turn's end, at the step limit unless `outcome` says otherwise. */
  const end = (
    key: string,
    outcome: TurnOutcome = { kind: "steps", steps: 200 },
  ): Block => ({
    key,
    at: 1,
    content: { kind: "turn_end", outcome, branches: null },
  });
  /** Each row of `items`, folded: a line's key, or a fold's or stack's. */
  const rows = (items: Block[], running = false) =>
    foldSteps(foldRepeats(items), running).map((row) =>
      "block" in row ? row.block.key : row.key,
    );

  it("folds a finished turn's calls and thoughts above its reply", () => {
    const turn = [user("u"), thought("t"), call("a", {}, null), reply("r")];
    expect(rows(turn)).toEqual(["u", "t-steps", "r"]);
    const [, steps] = foldSteps(foldRepeats(turn), false);
    expect(steps).toMatchObject({ calls: 1, failed: 0 });
    expect("rows" in steps && steps.rows).toEqual([
      { block: turn[1], at: 1 },
      { block: turn[2], at: 2 },
    ]);
  });

  it("counts the calls in a stack, and those that failed", () => {
    const failed = call("f", { status: "failed" }, null);
    const items = [user("u"), call("a"), call("b"), call("c"), failed];
    const [, steps] = foldSteps(foldRepeats([...items, reply("r")]), false);
    expect(steps).toMatchObject({ key: "a-steps", calls: 4, failed: 1 });
  });

  it("keeps an earlier reply, an effect and a waiting call out", () => {
    const paid = { what: "Paid", detail: "{}" };
    const items = [
      user("u"),
      reply("r1"),
      call("a", {}, null),
      effect("e"),
      call("pay", { effects: [paid] }, null),
      reply("r2"),
      call("w", { status: "waiting" }, null),
      approval("p", "w"),
      call("b", {}, null),
      reply("r3"),
    ];
    expect(rows(items)).toEqual([
      "u",
      "r1",
      "e",
      "pay",
      "r2",
      "w",
      "p",
      "a-steps",
      "r3",
    ]);
  });

  it("leaves a turn that only thought", () => {
    const thinking = [user("u"), thought("t"), reply("r")];
    expect(rows(thinking)).toEqual(["u", "t", "r"]);
  });

  it("folds the turns before a running one", () => {
    const turn = (n: string) => [
      user(`u${n}`),
      call(`a${n}`, {}, null),
      reply(`r${n}`),
    ];
    const items = [...turn("1"), ...turn("2")];
    expect(rows(items, true)).toEqual([
      "u1",
      "a1-steps",
      "r1",
      "u2",
      "a2",
      "r2",
    ]);
  });

  // The app's steps_test.dart holds the same cases, in the same order.

  it("folds a turn that ended at the limit with no reply", () => {
    const items = [
      user("u"),
      thought("t1"),
      call("a", {}, null),
      thought("t2"),
      call("b", { status: "failed" }, null),
      end("e"),
    ];
    expect(rows(items)).toEqual(["u", "t1-steps", "e"]);
    const [, steps] = foldSteps(foldRepeats(items), false);
    expect(steps).toMatchObject({ calls: 2, failed: 1 });
  });

  it("folds a turn stopped after a reply and more calls", () => {
    const items = [
      user("u"),
      call("a", {}, null),
      reply("r"),
      call("b", {}, null),
      call("c", {}, null),
      end("e", { kind: "stopped" }),
    ];
    expect(rows(items)).toEqual(["u", "r", "a-steps", "e"]);
  });

  it("folds all but a running turn's newest step from its fourth", () => {
    const turn = (n: number) => [
      user("u"),
      ...Array.from({ length: n }, (_, i) => call(`c${i}`, {}, null)),
    ];
    expect(rows(turn(3), true)).toEqual(["u", "c0", "c1", "c2"]);
    expect(rows(turn(4), true)).toEqual(["u", "c0-steps", "c3"]);
    expect(rows(turn(5), true)).toEqual(["u", "c0-steps", "c4"]);
    const [, steps] = foldSteps(foldRepeats(turn(4)), true);
    expect(steps).toMatchObject({ calls: 3, failed: 0 });
  });

  it("keeps a fold's key from running to finished", () => {
    const items = [
      user("u"),
      thought("t"),
      ...["a", "b", "c", "d"].map((key) => call(key, {}, null)),
    ];
    expect(rows(items, true)).toEqual(["u", "t-steps", "d"]);
    expect(rows([...items, reply("r")])).toEqual(["u", "t-steps", "r"]);
  });

  it("keeps a waiting call out of a running turn's steps", () => {
    const items = [
      user("u"),
      ...["a", "b", "c", "d"].map((key) => call(key, {}, null)),
      call("w", { status: "waiting" }, null),
    ];
    expect(rows(items, true)).toEqual(["u", "a-steps", "d", "w"]);
  });

  it("finds the rows that hold a block, outermost first", () => {
    const items = [
      user("u"),
      call("a"),
      call("b"),
      call("c"),
      thought("t"),
      reply("r"),
    ];
    const folded = foldSteps(foldRepeats(items), false);
    const keys = (key: string) => holders(folded, key).map((row) => row.key);
    expect(keys("b")).toEqual(["a-steps", "a-stack"]);
    expect(keys("t")).toEqual(["a-steps"]);
    expect(keys("r")).toEqual([]);
  });

  it("gives a finished turn's steps what its request cost", () => {
    const calls = ["a", "b", "c", "d"].map((key) => call(key, {}, null));
    const items = [user("u1", "u1", COST), ...calls, reply("r"), user("u2")];
    const steps = (items: Block[], running: boolean) =>
      foldSteps(foldRepeats(items), running).find((row) => "rows" in row);
    expect(steps(items, true)).toMatchObject({ key: "a-steps", cost: COST });
    // A running turn's figure is its run's, not its steps'.
    const running = [user("u", "u", COST), ...calls];
    expect(steps(running, true)).toMatchObject({ key: "a-steps", cost: null });
  });
});

describe("replyCosts", () => {
  it("gives a request's figure to its last reply, unless steps show it", () => {
    const items = [
      user("u1", "u1", COST),
      thought("t"),
      reply("r1"),
      user("u2", "u2", COST),
      call("a", {}, null),
      reply("r2"),
      user("u3", "u3", COST),
      reply("r3"),
      reply("r4"),
      user("u4"),
      reply("r5"),
    ];
    const costs = replyCosts(foldSteps(foldRepeats(items), false));
    expect([...costs]).toEqual([
      ["r1", COST],
      ["r4", COST],
    ]);
  });

  const costsOf = (items: Block[]) => [
    ...replyCosts(foldSteps(foldRepeats(items), false)),
  ];

  it("gives a cut turn's figure to its end only if it has no reply", () => {
    const asked = user("u", "u", COST);
    // What follows the turn takes nothing from it.
    for (const after of [[], [user("u2"), thought("t2"), reply("r2")]]) {
      expect(costsOf([asked, thought("t"), cutEnd("e"), ...after])).toEqual([
        ["e", COST],
      ]);
      expect(
        costsOf([asked, thought("t"), reply("r"), cutEnd("e"), ...after]),
      ).toEqual([["r", COST]]);
    }
  });

  it("leaves a cut turn's figure on its steps", () => {
    const items = [
      user("u", "u", COST),
      call("a", {}, null),
      thought("t"),
      cutEnd("e"),
    ];
    expect(costsOf(items)).toEqual([]);
    const rows = foldSteps(foldRepeats(items), false);
    expect(rows.find((row) => "rows" in row)).toMatchObject({ cost: COST });
  });

  describe("while a Continue waits to be sent", () => {
    const pending: Block = {
      key: "p",
      at: null,
      content: {
        kind: "pending_send",
        text: "Continue",
        shown: [
          { kind: "paragraph", inlines: [{ kind: "text", text: "Continue" }] },
        ],
        attachments: [],
        continues: true,
      },
    };
    /** The rows of `turn` and what follows it, as the chat runs. */
    const waiting = (...turn: Block[]) =>
      foldSteps(foldRepeats([user("u", "u", COST), ...turn, pending]), true);
    const calls = (keys: string[]) => keys.map((key) => call(key, {}, null));

    it("leaves a cut turn's figure on its steps, still folded", () => {
      for (const keys of [["a"], ["a", "b", "c", "d"]]) {
        const rows = waiting(...calls(keys), thought("t"), cutEnd("e"));
        expect(
          rows.map((row) => ("block" in row ? row.block.key : row.key)),
        ).toEqual(["u", "a-steps", "e", "p"]);
        expect(rows[1]).toMatchObject({ calls: keys.length, cost: COST });
        expect([...replyCosts(rows)]).toEqual([]);
      }
    });

    it("leaves it on a cut turn's reply, or on its end without one", () => {
      expect([
        ...replyCosts(waiting(thought("t"), reply("r"), cutEnd("e"))),
      ]).toEqual([["r", COST]]);
      expect([...replyCosts(waiting(thought("t"), cutEnd("e")))]).toEqual([
        ["e", COST],
      ]);
    });

    it("counts a turn with no end as running", () => {
      const few = waiting(...calls(["a"]));
      expect(few.some((row) => "rows" in row)).toBe(false);
      const many = waiting(...calls(["a", "b", "c", "d"]));
      expect(many[1]).toMatchObject({ key: "a-steps", calls: 3, cost: null });
    });
  });

  it("gives none to a thought alone in a turn that isn't cut off", () => {
    const stopped: Block = {
      key: "e",
      at: 1,
      content: {
        kind: "turn_end",
        outcome: { kind: "stopped" },
        branches: null,
      },
    };
    const asked = user("u", "u", COST);
    expect(costsOf([asked, thought("t")])).toEqual([]);
    expect(costsOf([asked, thought("t"), stopped])).toEqual([]);
  });
});

describe("endsCutTurn", () => {
  it("is true of a cut turn's last reply alone", () => {
    const items = [
      user("u1"),
      reply("r1"),
      user("u2"),
      reply("r2"),
      thought("t"),
      reply("r3"),
      cutEnd("e"),
      user("u3"),
      reply("r4"),
    ];
    const ends = items.filter((_, at) => endsCutTurn(items, at));
    expect(ends.map((block) => block.key)).toEqual(["r3"]);
  });
});

describe("a message that a turn's Continue sent", () => {
  const sent = (key: string, versions = false): Block => ({
    key,
    at: 1,
    content: {
      kind: "user",
      node: key,
      text: "Continue",
      shown: [
        { kind: "paragraph", inlines: [{ kind: "text", text: "Continue" }] },
      ],
      attachments: [],
      mine: true,
      routine: null,
      continues: true,
      branches: versions
        ? { index: 1, count: 2, previous: "n0", next: null }
        : null,
      cost: null,
    },
  });
  const pending = (continues: boolean): Block => ({
    key: "p",
    at: null,
    content: {
      kind: "pending_send",
      text: "Continue",
      shown: [
        { kind: "paragraph", inlines: [{ kind: "text", text: "Continue" }] },
      ],
      attachments: [],
      continues,
    },
  });

  it("shows nothing without versions or a wait", () => {
    for (const waits of [true, false]) {
      expect(showsNothing(sent("c"), waits)).toBe(true);
      expect(showsNothing(sent("c", true), waits)).toBe(false);
      expect(showsNothing(pending(true), waits)).toBe(!waits);
      // One the user typed always shows.
      expect(showsNothing(user("u", "Continue"), waits)).toBe(false);
      expect(showsNothing(pending(false), waits)).toBe(false);
    }
  });

  it("has a row while something holds it, not as it is being sent", () => {
    const hidden = (wait: SendWait | null) =>
      showsNothing(pending(true), continueWait(wait) !== null);
    expect(hidden(SENDING)).toBe(true);
    expect(hidden(null)).toBe(true);
    expect(hidden({ label: "Waiting for Cloud to wake", busy: true })).toBe(
      false,
    );
    expect(hidden({ label: "Not sent", busy: false })).toBe(false);
  });

  it("has its place at the row after it, or before it at the end", () => {
    const place = (items: Block[], key: string) =>
      placeOf(foldSteps(foldRepeats(items), false), key, false);
    const cut = [user("u"), thought("t"), cutEnd("e")];
    expect(place([...cut, sent("c"), reply("r")], "c")).toBe("r");
    const steps = [call("a", {}, null), reply("r")];
    expect(place([...cut, sent("c"), ...steps], "c")).toBe("a-steps");
    expect(place([...cut, sent("c")], "c")).toBe("e");
    // A block with a row, or none there, keeps its own key.
    expect(place([...cut, sent("c", true), reply("r")], "c")).toBe("c");
    expect(place([...cut, reply("r")], "u")).toBe("u");
    expect(place(cut, "x")).toBe("x");
  });
});
