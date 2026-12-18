// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  BlockContent,
  ChatView,
  MdBlock,
} from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import { toasts } from "../ui/toast.svelte";
import BlockView from "./BlockView.svelte";
import { expanded } from "./expanded.svelte";
import Reply from "./Reply.svelte";

/** The client, whose reports each test answers. */
const client = vi.hoisted(() => ({ reportReply: vi.fn() }));
vi.mock("../lib/views.svelte", async (original) => ({
  ...(await original<typeof import("../lib/views.svelte")>()),
  connected: async () => client,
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

const show = (model: string, last = false) =>
  render(Reply, {
    key: "k",
    chat: "c1",
    content: reply(model),
    running: false,
    endsTurn: true,
    last,
    effectsAfter: () => [],
  });

/** A touch screen, which has no hover, or a screen with a mouse. */
function touch(touch: boolean) {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: touch && query === "(hover: none)",
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
}

afterEach(() => {
  vi.unstubAllGlobals();
  views.chat = null;
  views.models = [];
  expanded.clear();
  client.reportReply.mockReset();
  toasts.length = 0;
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

  it("is none where the chat is set to it", () => {
    const chat: ChatView = {
      id: "c1",
      home: "h",
      title: "Standups",
      model: "glm-5.3",
      run: "idle",
      model_quiet: false,
      waiting_since: null,
      pending: false,
      held: false,
      browser: false,
    };
    views.chat = chat;
    expect(show("glm-5.3").target.querySelector(".model")).toBeNull();
    expect(
      show("deepseek-v4-1-flash").target.querySelector(".model"),
    ).not.toBeNull();
  });
});

describe("a reply's actions", () => {
  const actions = (target: Element) => target.querySelector(".actions")!;
  const shown = (target: Element) =>
    actions(target).classList.contains("shown");

  it("always show under the chat's last reply", () => {
    expect(shown(show("m", true).target)).toBe(true);
  });

  it("show under another on hover or focus, each named and focusable", () => {
    touch(false);
    const { target } = show("m");
    expect(shown(target)).toBe(false);
    const buttons = [...actions(target).querySelectorAll("button")];
    expect(buttons.map((b) => b.getAttribute("aria-label"))).toEqual([
      "Copy reply",
      "Regenerate reply",
      "New chat from here",
      "Report reply",
    ]);
    buttons[0].focus();
    expect(document.activeElement).toBe(buttons[0]);
    // A click shows nothing more where a pointer hovers.
    target.querySelector<HTMLElement>(".reply")!.click();
    flushSync();
    expect(shown(target)).toBe(false);
  });

  it("show and hide on a phone with a tap of the reply", () => {
    touch(true);
    const { target } = show("m");
    const tap = (on: string) => {
      target.querySelector<HTMLElement>(on)!.click();
      flushSync();
    };
    tap(".reply");
    expect(shown(target)).toBe(true);
    // A tap on an action does what it says, and leaves them shown.
    tap("[aria-label='Copy reply']");
    expect(shown(target)).toBe(true);
    tap(".reply");
    expect(shown(target)).toBe(false);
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
  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 5_000, interval: 5 });
  /** "Send report" is busy. */
  const busy = (shown: ReturnType<typeof show>) =>
    shown.control("Send report").getAttribute("aria-disabled") === "true";

  it("is an action of a turn's last reply, after Fork", () => {
    expect(actions(show("m").target)).toEqual([
      "Copy reply",
      "Regenerate reply",
      "New chat from here",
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

  it("opens a dialog that says what a report sends", () => {
    const shown = show("m");
    const dialog = report(shown.target);
    expect(dialog.open).toBe(true);
    expect(dialog.querySelector("h2")?.textContent).toBe("Report this reply");
    expect(shown.lines()).toEqual([
      "Lexe can't read your chats, so this report sends Lexe the reply " +
        "above, the model's name and anything you write here.",
    ]);
    expect(dialog.querySelector("label")?.textContent).toBe(
      "What was wrong (optional)",
    );
    expect(
      [...dialog.querySelectorAll("button")].map((e) => e.textContent?.trim()),
    ).toEqual(["Cancel", "Send report"]);
  });

  it("sends the reply and the note, busy until sent, then closes and says so", async () => {
    let answer = () => {};
    client.reportReply.mockReturnValueOnce(
      new Promise<void>((resolve) => {
        answer = resolve;
      }),
    );
    const shown = show("m");
    report(shown.target);
    shown.fill("textarea", "Wrong tide");
    shown.click("Send report");
    await until(() =>
      expect(client.reportReply).toHaveBeenCalledWith("n1", "Wrong tide"),
    );
    expect(busy(shown)).toBe(true);
    expect(shown.target.querySelector("textarea")?.disabled).toBe(true);
    expect(toasts).toEqual([]);

    answer();
    await until(() => expect(shown.target.querySelector("dialog")).toBeNull());
    expect(toasts.map((t) => t.message)).toEqual(["Report sent. Thank you."]);
    expect(client.reportReply).toHaveBeenCalledTimes(1);
  });

  it("says why a report failed, and stays open to try again", async () => {
    const words = "You have sent many reports today. Try again tomorrow.";
    client.reportReply.mockRejectedValueOnce({
      kind: "rate_limited",
      message: words,
    });
    const shown = show("m");
    const dialog = report(shown.target);
    shown.click("Send report");
    await until(() => expect(shown.lines()).toContain(words));
    expect(client.reportReply).toHaveBeenCalledWith("n1", "");
    expect(dialog.open).toBe(true);
    expect(busy(shown)).toBe(false);
    expect(toasts).toEqual([]);
  });

  it("closes by Cancel, sending nothing", () => {
    const shown = show("m");
    report(shown.target);
    shown.click("Cancel");
    expect(shown.target.querySelector("dialog")).toBeNull();
    expect(client.reportReply).not.toHaveBeenCalled();
  });
});
