// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { Block, ChatView, HomeView } from "../../wasm/lexe_bot_wasm.js";
import { NO_BLOCKS } from "../lib/blocks";
import { chatPath, navigate } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { creditsView } from "../test/credits";
import { sizeMessageList } from "../test/list";
import { render } from "../test/mount.svelte";
import ChatPage from "./ChatPage.svelte";

sizeMessageList();

const home: HomeView = {
  id: "h",
  name: "Cloud",
  kind: "cloud",
  state: { kind: "online", computer: "ready" },
  selected: true,
  disk: null,
  deletion: null,
  sandbox: null,
  update: null,
  files_gone_before: null,
  connections: [],
  connectors: [],
  connect: { can: null, flow: null, listed: null },
  new_chat: { kind: "plain", suggestions: [] },
  files: {
    folder: null,
    file: null,
    changes_files: false,
    has_trash: false,
    trash: null,
  },
  memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
  level: null,
  enclave: null,
};
const chat: ChatView = {
  id: "c",
  home: "h",
  title: "Standups",
  model: null,
  run: "idle",
  model_quiet: false,
  cost: null,
  waiting_since: null,
  pending: false,
  held: true,
  browser: false,
  bot: null,
  level: null,
};

const message: Block = {
  key: "u",
  at: 1,
  content: {
    kind: "user",
    node: "u",
    text: "Add my standups",
    shown: [
      {
        kind: "paragraph",
        inlines: [{ kind: "text", text: "Add my standups" }],
      },
    ],
    attachments: [],
    mine: true,
    routine: null,
    continues: false,
    branches: null,
    cost: null,
  },
};
type Call = Extract<Block["content"], { kind: "tool_call" }>;
/** A call that added the event `title`, or as `change` has it. */
const added = (
  key: string,
  title: string,
  change: Partial<Call> = {},
): Block => ({
  key,
  at: 1,
  content: {
    kind: "tool_call",
    node: key,
    name: "create_event",
    title: { action: "Added an event", detail: title },
    repeats: "Added an event",
    input: "{}",
    status: "done",
    exit_code: null,
    working_since: null,
    output: [{ kind: "text", text: "Added." }],
    effects: [],
    watch: false,
    branches: null,
    ...change,
  },
});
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
/** A call that failed to ask `question`, as a model may again and again. */
const asked = (key: string, question: string) =>
  added(key, question, {
    name: "ask_user",
    title: { action: "Asking", detail: question },
    repeats: "\nAsking",
    status: "failed",
    output: [{ kind: "text", text: "Give 2 to 6 options." }],
  });
/** A command, `npm test`, that exited with `code`. */
const tested = (key: string, code: number) =>
  added(key, "npm test", {
    name: "shell",
    title: { action: "Ran", detail: "npm test" },
    repeats: "\nRan\nnpm test",
    status: "failed",
    exit_code: code,
    output: [
      { kind: "text", text: `1 failing\n\nCommand exited with code ${code}` },
    ],
  });
/** Three standups and a lunch, a thought between two of them. */
const run = [
  message,
  added("a", "Standup"),
  added("b", "Standup"),
  thought,
  added("c", "Lunch"),
  added("d", "Standup"),
];

/** `e`'s words, but for those hidden from a screen reader. */
function spoken(e: Element): string {
  const said = (node: Node): string => {
    if (!(node instanceof Element)) return node.textContent ?? "";
    if (node.getAttribute("aria-hidden") === "true") return "";
    return [...node.childNodes].map(said).join("");
  };
  return said(e).replace(/\s+/g, " ").trim();
}

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

/** `e`'s words, but for those only a screen reader hears. */
function shown(e: Element): string | undefined {
  const copy = e.cloneNode(true) as Element;
  for (const heard of copy.querySelectorAll(".sr-only")) heard.remove();
  return words(copy);
}

describe("calls in a row that did the same thing", () => {
  afterEach(() => {
    views.chat = null;
    views.blocks = NO_BLOCKS;
    navigate("/", { replace: true });
  });

  /**
   * Chat `c`'s page, showing `items`, a finished turn whose steps are opened,
   * as its calls fold into them.
   */
  function open(items: Block[]) {
    views.homes = [home];
    views.credits = creditsView(null);
    views.chat = chat;
    views.blocks = { chat: chat.id, items };
    const page = render(ChatPage, { routed: chat.id });
    const steps = page.target.querySelector<HTMLElement>(".steps .toggle");
    if (steps?.getAttribute("aria-expanded") === "false") {
      steps.click();
      flushSync();
    }
    const stack = () => page.target.querySelector(".stack");
    const toggle = () => stack()?.querySelector<HTMLElement>(".toggle");
    /** Each line in the stack: its own toggle's words. */
    const lines = () =>
      [...(stack()?.querySelectorAll(".lines .toggle") ?? [])].map(words);
    return { ...page, stack, toggle, lines };
  }

  it("show as one line, closed: what, to what, and how many times", () => {
    const page = open(run);
    expect(page.target.querySelectorAll(".stack")).toHaveLength(1);
    expect(shown(page.toggle()!)).toBe(
      "Added an event Standup, Lunch · 4 times",
    );
    // The call's icon, plain, in place of a filled count.
    expect(page.toggle()?.querySelector(".icon svg")).not.toBeNull();
    expect(spoken(page.toggle()!)).toBe("Added an event, 4 times");
    expect(page.toggle()?.getAttribute("aria-expanded")).toBe("false");
    expect(page.lines()).toEqual([]);
    // Calls that went well need no mark.
    expect(page.toggle()?.querySelector(".pill")).toBeNull();
  });

  it("say that they failed as a failed call's line does, but not why", () => {
    const page = open([
      message,
      asked("a", "Which size?"),
      asked("b", "What size?"),
      thought,
      asked("c", "Which size?"),
      asked("d", "Your size?"),
    ]);
    expect(shown(page.toggle()!)).toBe(
      "Asking Which size?, What size?, Your size? · 4 times Failed",
    );
    expect(spoken(page.toggle()!)).toBe("Asking, 4 times, failed");
    expect(page.toggle()?.querySelector(".why")).toBeNull();

    // Each line says why.
    page.toggle()?.click();
    flushSync();
    expect(page.lines()).toContain(
      "Asking Which size? Failed Give 2 to 6 options.",
    );
  });

  it("show the exit status of commands that all exited with the same", () => {
    const exited = [message, tested("a", 2), tested("b", 2), tested("c", 2)];
    const page = open(exited);
    const pill = () => words(page.toggle()?.querySelector(".pill"));
    expect(pill()).toBe("Exit 2");
    expect(spoken(page.toggle()!)).toBe("Ran, 3 times, exit 2");

    // Else, "Failed".
    const mixed = [message, tested("a", 2), tested("b", 1), tested("c", 2)];
    views.blocks = { chat: chat.id, items: mixed };
    flushSync();
    expect(pill()).toBe("Failed");
  });

  it("open to each line as it shows outside, and the thought between", () => {
    const page = open(run);
    page.toggle()?.click();
    flushSync();
    expect(page.toggle()?.getAttribute("aria-expanded")).toBe("true");
    expect(page.lines()).toEqual([
      "Added an event Standup Done",
      "Added an event Standup Done",
      "Reasoning",
      "Added an event Lunch Done",
      "Added an event Standup Done",
    ]);

    // Each opens as it does outside.
    const first = page.stack()?.querySelector<HTMLElement>(".lines .toggle");
    first?.click();
    flushSync();
    expect(words(page.stack()?.querySelector(".lines .card"))).toContain(
      "Added.",
    );
  });

  it("stay open as the run grows", () => {
    const page = open(run.slice(0, 4));
    expect(page.stack()).toBeNull();
    views.blocks = { chat: chat.id, items: run.slice(0, 5) };
    flushSync();
    page.toggle()?.click();
    flushSync();
    expect(page.lines()).toHaveLength(4);

    views.blocks = { chat: chat.id, items: run };
    flushSync();
    expect(page.toggle()?.getAttribute("aria-expanded")).toBe("true");
    expect(words(page.toggle()?.querySelector(".times"))).toBe("· 4 times");
    expect(page.lines()).toHaveLength(5);
  });

  it("open for a link to a line of theirs, which goes to them", async () => {
    navigate(chatPath(chat.id, "c"));
    const page = open(run);
    const marked = () => page.target.querySelector(".window > li.marked");
    await expect.poll(marked).not.toBeNull();
    expect(marked()?.querySelector(".stack")).toBe(page.stack());
    expect(page.toggle()?.getAttribute("aria-expanded")).toBe("true");
    expect(page.lines()).toContain("Added an event Lunch Done");
  });
});
