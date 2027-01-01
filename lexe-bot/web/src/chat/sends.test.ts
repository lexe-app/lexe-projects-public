// @vitest-environment happy-dom
import { type ComponentProps, flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type { BlockContent, Intent } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";

const dispatch = vi.hoisted(() => vi.fn((_: Intent) => {}));
vi.mock("../lib/views.svelte", () => ({
  dispatch,
  onAccountGone: () => () => {},
  onChatGone: () => () => {},
  views: { chat: null, models: [], homes: [] },
}));

/** `content` as a chat's last block, which a message may be sent after. */
function block(content: BlockContent, sends: boolean) {
  const props: ComponentProps<typeof BlockView> = {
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
  };
  return render(BlockView, props);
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
  shown: [{ kind: "paragraph", inlines: [{ kind: "text", text: "Hi" }] }],
  attachments: [],
  mine: true,
  routine: null,
  continues: false,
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

describe("a message that a turn's Continue sent", () => {
  const PENDING: BlockContent = {
    kind: "pending_send",
    text: "Continue",
    shown: [
      { kind: "paragraph", inlines: [{ kind: "text", text: "Continue" }] },
    ],
    attachments: [],
    continues: false,
  };

  it("shows nothing, where one the user typed has its bubble", () => {
    const typed = block({ ...USER, text: "Continue" }, true);
    expect(typed.target.querySelector(".bubble")).not.toBeNull();

    const { target, text } = block(
      { ...USER, text: "Continue", continues: true },
      true,
    );
    expect(target.querySelector(".bubble")).toBeNull();
    expect(target.querySelector("button")).toBeNull();
    expect(text()).toBe("");
  });

  it("shows its versions alone, where it has others", () => {
    const branches = { index: 1, count: 2, previous: "n0", next: null };
    const { target, text } = block(
      { ...USER, text: "Continue", continues: true, branches },
      true,
    );
    expect(target.querySelector(".bubble")).toBeNull();
    expect(text()).toBe("Version 2 / 2");
    const labels = [...target.querySelectorAll("button")].map((button) =>
      button.getAttribute("aria-label"),
    );
    expect(labels).toEqual(["Previous version", "Next version"]);
  });

  it("shows only what holds it, and not that it is being sent", () => {
    const typed = block(PENDING, true);
    expect(typed.target.querySelector(".bubble")).not.toBeNull();
    expect(typed.target.querySelector(".status")).not.toBeNull();

    const shown = block({ ...PENDING, continues: true }, true);
    expect(shown.text()).toBe("");
    shown.set({ sending: { label: "Waiting for Cloud to wake", busy: true } });
    expect(shown.text()).toBe("Waiting for Cloud to wake");
    expect(shown.target.querySelector(".bubble")).toBeNull();
    // Its halted home's notice says why it waits.
    shown.set({ sending: null });
    expect(shown.text()).toBe("");
  });
});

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
