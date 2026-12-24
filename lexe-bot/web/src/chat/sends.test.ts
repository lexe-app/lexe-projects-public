// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type { BlockContent, Intent } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";

const dispatch = vi.hoisted(() => vi.fn((_: Intent) => {}));
vi.mock("../lib/views.svelte", () => ({
  dispatch,
  views: { chat: null, models: [], homes: [] },
}));

/** `content` as a chat's last block, which a message may be sent after. */
function block(content: BlockContent, sends: boolean) {
  return render(BlockView, {
    block: { key: content.kind, at: null, content },
    chat: "c1",
    running: false,
    endsTurn: true,
    lastReply: true,
    effectsAfter: () => [],
    effectsAfterMessage: () => [],
    turnMessage: "n0",
    oncontinue: () => {},
    sends,
  });
}

/** Once the promises under way have run. */
const settled = () => new Promise((resolve) => setTimeout(resolve));

/** The labels of the actions under `target`'s message or reply. */
const actions = (target: Element) =>
  [...target.querySelectorAll(".actions button")].map((button) =>
    button.getAttribute("aria-label"),
  );

const USER: BlockContent = {
  kind: "user",
  node: "n1",
  text: "Hi",
  attachments: [],
  mine: true,
  routine: null,
  branches: null,
  cost: null,
};
const REPLY: BlockContent = {
  kind: "assistant",
  node: "n2",
  markdown: [],
  streaming: false,
  model: "m",
  branches: null,
};
const STEPS: BlockContent = {
  kind: "turn_end",
  outcome: { kind: "steps", steps: 40 },
  branches: null,
};
const CUT: BlockContent = {
  kind: "turn_end",
  outcome: { kind: "cut" },
  branches: null,
};
const NO_ANSWER: BlockContent = {
  kind: "turn_end",
  outcome: { kind: "no_answer" },
  branches: null,
};
const QUESTION: BlockContent = {
  kind: "question",
  call: "c1",
  question: "Which size?",
  options: ["Small", "Large"],
  state: { kind: "waiting" },
};

describe("a chat's blocks, while no message may be sent", () => {
  it("offer no edit, rewind or regenerate, and keep the rest", () => {
    for (const sends of [true, false]) {
      expect(actions(block(USER, sends).target)).toEqual([
        "Copy message",
        ...(sends ? ["Edit message", "More for this message"] : []),
      ]);
      expect(actions(block(REPLY, sends).target)).toEqual([
        "Copy reply",
        ...(sends ? ["Regenerate reply"] : []),
        "More for this reply",
      ]);
    }
  });

  it("disable Continue and a question's answers, and offer no retry", () => {
    for (const sends of [true, false]) {
      for (const end of [STEPS, CUT]) {
        const go = block(end, sends).control("Continue") as HTMLButtonElement;
        expect(go.disabled).toBe(!sends);
      }
      const retry = block(NO_ANSWER, sends).target.querySelector("button");
      expect(retry?.textContent?.trim()).toBe(sends ? "Try again" : undefined);
      const answers = block(QUESTION, sends).target.querySelectorAll("button");
      expect([...answers].map((answer) => answer.disabled)).toEqual([
        !sends,
        !sends,
      ]);
    }
  });

  /** `USER`, its edit open with "Hello" typed; and Enter in the edit. */
  function editing() {
    const shown = block(USER, true);
    shown.target
      .querySelector<HTMLElement>('[aria-label="Edit message"]')!
      .click();
    flushSync();
    shown.fill(".edit textarea", "Hello");
    const enter = () =>
      shown.target
        .querySelector(".edit textarea")!
        .dispatchEvent(
          new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
        );
    return { ...shown, enter };
  }

  it("sends no edit begun before, by Send or Enter", async () => {
    dispatch.mockClear();
    const shown = editing();
    shown.set({ sends: false });
    expect((shown.control("Send") as HTMLButtonElement).disabled).toBe(true);
    shown.enter();
    await settled();
    expect(dispatch).not.toHaveBeenCalled();
  });

  it("sends no edit whose limit came while it was confirmed", async () => {
    dispatch.mockClear();
    const shown = editing();
    shown.enter();
    shown.set({ sends: false });
    await settled();
    expect(dispatch).not.toHaveBeenCalled();
  });
});
