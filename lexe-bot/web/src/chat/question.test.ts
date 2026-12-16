// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  Block,
  BlockContent,
  Client,
  QuestionState,
} from "../../wasm/lexe_bot_wasm.js";
import { announceChanges, live } from "../lib/announce.svelte";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import QuestionCard from "./QuestionCard.svelte";

const sent: Record<string, unknown>[] = [];
connect({
  subscribe() {},
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);
afterEach(() => {
  sent.length = 0;
  vi.useRealTimers();
});

type Asked = Extract<BlockContent, { kind: "question" }>;

const WAITING: QuestionState = { kind: "waiting" };

const question = (state: QuestionState = WAITING): Asked => ({
  kind: "question",
  call: "c1",
  question: "Which size?",
  options: ["Small", "Medium", "Large"],
  state,
});

/** The card in `state`, and each button's words and whether it is live. */
function card(state = WAITING, running = false) {
  const { question: asked, options } = question(state);
  const page = render(QuestionCard, {
    chat: "chat-1",
    question: asked,
    options,
    status: state,
    running,
  });
  const buttons = () =>
    [...page.target.querySelectorAll("button")].map((b) => ({
      option: b.textContent?.trim(),
      live: !b.disabled,
      pressed: b.getAttribute("aria-pressed"),
    }));
  return { ...page, buttons };
}

describe("a question's card", () => {
  it("shows the question over a live button per option", () => {
    const { target, buttons } = card();
    // A group of the buttons, named by the question.
    const legend = target.querySelector("fieldset > legend");
    expect(legend?.textContent).toBe("Which size?");
    expect(buttons()).toEqual([
      { option: "Small", live: true, pressed: null },
      { option: "Medium", live: true, pressed: null },
      { option: "Large", live: true, pressed: null },
    ]);
  });

  it("says that an option is a reply, until it is answered", () => {
    const { target, set } = card();
    const lead = () => target.querySelector("legend + p")?.textContent;
    expect(lead()).toBe("Reply with:");

    set({ status: { kind: "answered", picked: 0 } });
    expect(lead()).toBeUndefined();
  });

  it("sends an option's text once, and its buttons die at the tap", () => {
    const { click, buttons } = card();
    click("Medium");
    click("Large");
    expect(sent).toEqual([
      { kind: "send", chat: "chat-1", text: "Medium", model: null },
    ]);
    expect(buttons().map((b) => b.live)).toEqual([false, false, false]);
  });

  it("is dead while a turn runs", () => {
    const { click, buttons, set } = card(WAITING, true);
    click("Small");
    expect(sent).toEqual([]);
    expect(buttons().map((b) => b.live)).toEqual([false, false, false]);

    set({ running: false });
    expect(buttons().map((b) => b.live)).toEqual([true, true, true]);
  });

  it("marks the option answered, and none once answered otherwise", () => {
    const { buttons, set } = card({ kind: "answered", picked: 2 });
    expect(buttons()).toEqual([
      { option: "Small", live: false, pressed: "false" },
      { option: "Medium", live: false, pressed: "false" },
      { option: "Large", live: false, pressed: "true" },
    ]);

    set({ status: { kind: "answered", picked: null } });
    expect(buttons().map((b) => b.pressed)).toEqual([
      "false",
      "false",
      "false",
    ]);
    expect(buttons().every((b) => !b.live)).toBe(true);
  });

  it("is read out with its options when it asks", () => {
    vi.useFakeTimers();
    const call: Block = {
      key: "q",
      at: null,
      content: {
        kind: "tool_call",
        title: { action: "Asking", detail: "Which size?" },
      } as BlockContent,
    };
    const asked = { ...call, content: question() };
    announceChanges(
      { chat: "c", items: [call] },
      { kind: "blocks", chat: "c", keys: null, blocks: [asked] },
    );
    vi.runAllTimers();
    expect(live.message).toBe(
      "The agent asks: Which size? Small, Medium, Large.",
    );
  });
});
