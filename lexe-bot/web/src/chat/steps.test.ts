// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type {
  Block,
  ChatView,
  CostView,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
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
  title: "Lisbon",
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

/** The message, whose request cost `cost`. */
const ask = (cost: CostView | null = null): Block => ({
  key: "u",
  at: 1,
  content: {
    kind: "user",
    node: "u",
    text: "Plan three days in Lisbon",
    shown: [
      {
        kind: "paragraph",
        inlines: [{ kind: "text", text: "Plan three days in Lisbon" }],
      },
    ],
    attachments: [],
    mine: true,
    routine: null,
    continues: false,
    branches: null,
    cost,
  },
});
const message = ask();
/** A call that read `page`, done or failed. */
const read = (key: string, page: string, failed = false): Block => ({
  key,
  at: 1,
  content: {
    kind: "tool_call",
    node: key,
    name: "read_page",
    title: { action: "Read a page", detail: page },
    repeats: null,
    input: "{}",
    status: failed ? "failed" : "done",
    exit_code: null,
    working_since: null,
    output: [{ kind: "text", text: failed ? "403 Forbidden" : "Read." }],
    effects: [],
    watch: false,
    branches: null,
  },
});
const effect: Block = {
  key: "e",
  at: 1,
  content: {
    kind: "effect",
    node: "e",
    what: "Sent an email to sam@example.com",
    detail: "{}",
  },
};
const reply: Block = {
  key: "r",
  at: 1,
  content: {
    kind: "assistant",
    node: "r",
    markdown: [
      { kind: "paragraph", inlines: [{ kind: "text", text: "Day one…" }] },
    ],
    streaming: false,
    model: "",
    branches: null,
  },
};
/** Three pages read, one refused, an email sent, and the plan. */
const turn = [
  message,
  read("a", "visitlisbon.example"),
  read("b", "booking.example", true),
  effect,
  read("c", "timeout.example"),
  reply,
];

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

describe("a turn's steps", () => {
  afterEach(() => {
    views.chat = null;
    views.blocks = NO_BLOCKS;
    navigate("/", { replace: true });
  });

  /** Chat `c`'s page, showing `items`, its turn running if `run` says. */
  function open(items: Block[], run: ChatView["run"] = "idle") {
    views.homes = [home];
    views.credits = creditsView(null);
    views.chat = { ...chat, run };
    views.blocks = { chat: chat.id, items };
    const page = render(ChatPage, { routed: chat.id });
    const steps = () => page.target.querySelector(".steps");
    /** What is under the opened summary, first to last. */
    const body = () => [...(steps()?.querySelector(".body")?.children ?? [])];
    const toggle = () => steps()?.querySelector<HTMLElement>(".toggle");
    /** The calls shown, by their titles' details. */
    const calls = () =>
      [...page.target.querySelectorAll(".tool .detail")].map(words);
    return { ...page, steps, body, toggle, calls };
  }

  it("show as one closed line above the reply, the effect out", () => {
    const page = open(turn);
    expect(words(page.toggle())).toBe("3 steps, 1 failed");
    expect(page.toggle()?.getAttribute("aria-expanded")).toBe("false");
    expect(page.calls()).toEqual([]);
    // The effect, then the steps, then the reply, each its own row.
    const rows = [...page.target.querySelectorAll(".window > li")];
    const at = (part: string) =>
      rows.findIndex((row) => row.querySelector(part));
    expect([".effect-what", ".steps", ".md"].map(at)).toEqual([1, 2, 3]);
  });

  it("open to each call as it shows outside", () => {
    const page = open(turn);
    page.toggle()?.click();
    flushSync();
    expect(page.toggle()?.getAttribute("aria-expanded")).toBe("true");
    expect(page.calls()).toEqual([
      "visitlisbon.example",
      "booking.example",
      "timeout.example",
    ]);
  });

  it("say what the request cost, and open to its split first", () => {
    const cost: CostView = {
      credits: "167 credits",
      searches: 2,
      search_credits: "150",
      model_credits: "17",
    };
    const page = open([ask(cost), ...turn.slice(1)]);
    expect(words(page.toggle())).toBe("3 steps, 1 failed");
    page.toggle()?.click();
    flushSync();
    expect(page.body()).toHaveLength(2);
    expect(words(page.body()[0].querySelector("p"))).toBe(
      "About 167 credits, including 2 web searches.",
    );
    expect(words(page.body()[0].querySelector("p:last-child"))).toBe(
      "150 credits for searches and 17 for the model.",
    );
    expect(page.calls()).toHaveLength(3);

    // A call logged after the turn, as its title's, raises the figure and
    // its split in place.
    const raised = { ...cost, credits: "170 credits", model_credits: "20" };
    views.blocks = { chat: chat.id, items: [ask(raised), ...turn.slice(1)] };
    flushSync();
    expect(words(page.toggle())).toBe("3 steps, 1 failed");
    expect(words(page.body()[0].querySelector("p"))).toBe(
      "About 170 credits, including 2 web searches.",
    );
    expect(words(page.body()[0].querySelector("p:last-child"))).toBe(
      "150 credits for searches and 20 for the model.",
    );
  });

  it("show the estimate above steps that made no web search", () => {
    const cost: CostView = {
      credits: "25 credits",
      searches: 0,
      search_credits: "0",
      model_credits: "25",
    };
    const page = open([ask(cost), ...turn.slice(1)]);
    page.toggle()?.click();
    flushSync();
    expect(words(page.toggle())).toBe("3 steps, 1 failed");
    expect(words(page.body()[0].querySelector("p"))).toBe("About 25 credits.");
    expect(page.body()[0].querySelectorAll("p")).toHaveLength(2);
    expect(page.calls()).toHaveLength(3);
  });

  it("say one web search as such, and group a count's thousands", () => {
    const one: CostView = {
      credits: "92 credits",
      searches: 1,
      search_credits: "75",
      model_credits: "17",
    };
    const page = open([ask(one), ...turn.slice(1)]);
    page.toggle()?.click();
    flushSync();
    const split = () => words(page.body()[0].querySelector("p"));
    expect(split()).toBe("About 92 credits, including 1 web search.");

    const many = {
      ...one,
      credits: "90,017 credits",
      searches: 1_200,
      search_credits: "90,000",
    };
    views.blocks = { chat: chat.id, items: [ask(many), ...turn.slice(1)] };
    flushSync();
    expect(split()).toBe("About 90,017 credits, including 1,200 web searches.");
  });

  it("say one step as such", () => {
    const page = open([message, read("a", "visitlisbon.example"), reply]);
    expect(words(page.toggle())).toBe("1 step");
  });

  it("show one by one while the running turn has three", () => {
    const page = open(turn, "thinking");
    expect(page.steps()).toBeNull();
    expect(page.calls()).toHaveLength(3);
  });

  it("fold but the newest once the running turn has four", () => {
    const fourth = read("d", "lisbonlux.example");
    const page = open([...turn.slice(0, 5), fourth], "thinking");
    expect(words(page.toggle())).toBe("3 steps, 1 failed");
    expect(page.calls()).toEqual(["lisbonlux.example"]);
  });

  it("open for a link to a call of theirs", async () => {
    navigate(chatPath(chat.id, "b"));
    const page = open(turn);
    const marked = () => page.target.querySelector(".window > li.marked");
    await expect.poll(marked).not.toBeNull();
    expect(marked()?.querySelector(".steps")).toBe(page.steps());
    expect(page.toggle()?.getAttribute("aria-expanded")).toBe("true");
    expect(page.calls()).toContain("booking.example");
  });
});
