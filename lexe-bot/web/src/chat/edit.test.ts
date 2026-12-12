// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Block, Intent, RoutineRef } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";

const { dispatched } = vi.hoisted(() => ({ dispatched: [] as Intent[] }));
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: Intent) => dispatched.push(intent),
  views: { chat: null, models: [], homes: [] },
}));

const TOO_LONG = "Too long: a message can carry 100,000 characters at most.";

/** A person's message "Hi", being edited. */
function editing() {
  const block: Block = {
    key: "k",
    at: null,
    content: {
      kind: "user",
      node: "n1",
      text: "Hi",
      attachments: [],
      mine: true,
      routine: null,
      branches: null,
    },
  };
  const shown = render(BlockView, {
    block,
    chat: "c1",
    running: false,
    endsTurn: true,
    effectsAfter: () => [],
    turnMessage: null,
  });
  shown.target
    .querySelector<HTMLElement>('[aria-label="Edit message"]')!
    .click();
  flushSync();
  const field = () =>
    shown.target.querySelector<HTMLTextAreaElement>(".edit textarea");
  const send = () => shown.control("Send") as HTMLButtonElement;
  const type = (text: string) => shown.fill(".edit textarea", text);
  /** Pastes `text` at the end of the field's text. */
  const paste = (text: string) => {
    const end = field()!.value.length;
    field()!.setSelectionRange(end, end);
    const event = new Event("paste", { bubbles: true, cancelable: true });
    const data = { types: ["text/plain"], getData: () => text };
    Object.defineProperty(event, "clipboardData", { value: data });
    field()!.dispatchEvent(event);
    flushSync();
    return event;
  };
  return { ...shown, field, send, type, paste };
}

const until = (check: () => void) => vi.waitFor(check, { interval: 5 });

/** The message "Water the plants", which a run of `routine` sent, shown. */
function fromRoutine(routine: RoutineRef) {
  const block: Block = {
    key: "k",
    at: null,
    content: {
      kind: "user",
      node: "n1",
      text: "Water the plants",
      attachments: [],
      mine: false,
      routine,
      branches: null,
    },
  };
  return render(BlockView, {
    block,
    chat: "c1",
    running: false,
    endsTurn: true,
    effectsAfter: () => [],
    turnMessage: null,
  });
}

beforeEach(() => {
  dispatched.length = 0;
});

describe("an edit open when a turn starts", () => {
  it("can't be sent until the turn ends, and keeps its text", async () => {
    const shown = editing();
    shown.type("Hello");
    shown.set({ running: true });
    expect(shown.send().disabled).toBe(true);
    // As Enter does.
    shown.submit();
    await new Promise((resolve) => setTimeout(resolve));
    flushSync();
    expect(shown.field()?.value).toBe("Hello");
    expect(dispatched).toEqual([]);

    shown.set({ running: false });
    expect(shown.send().disabled).toBe(false);
    shown.submit();
    await until(() => expect(shown.field()).toBeNull());
    expect(dispatched).toEqual([
      { kind: "edit", chat: "c1", node: "n1", text: "Hello" },
    ]);
  });
});

describe("an edit past the message cap", () => {
  it("stays open with its text, sending nothing, until under it", async () => {
    const shown = editing();
    const long = "a".repeat(100_001);
    shown.type(long);
    // As Enter does.
    shown.submit();
    await new Promise((resolve) => setTimeout(resolve));
    flushSync();
    expect(shown.field()?.value).toBe(long);
    expect(dispatched).toEqual([]);
    expect(shown.send().disabled).toBe(true);
    expect(shown.lines()).toEqual([TOO_LONG]);

    const most = "a".repeat(100_000);
    shown.type(most);
    expect(shown.send().disabled).toBe(false);
    expect(shown.lines()).toEqual([]);
    shown.submit();
    await until(() => expect(shown.field()).toBeNull());
    expect(dispatched).toEqual([
      { kind: "edit", chat: "c1", node: "n1", text: most },
    ]);
  });

  it("keeps out a paste past it, saying why", () => {
    const shown = editing();
    expect(shown.paste("a".repeat(99_998)).defaultPrevented).toBe(false);
    expect(shown.lines()).toEqual([]);

    expect(shown.paste("a".repeat(99_999)).defaultPrevented).toBe(true);
    expect(shown.field()?.value).toBe("Hi");
    expect(shown.lines()).toEqual([TOO_LONG]);
    expect(shown.send().disabled).toBe(false);

    // Until the text changes.
    shown.type("Hi there");
    expect(shown.lines()).toEqual([]);
  });
});

describe("a message that a routine's run sent", () => {
  it("names the routine, and offers Copy, but neither Edit nor Rewind", () => {
    const shown = fromRoutine({ id: "r", name: "Plants" });
    expect(shown.lines()).toContain("Routine: Plants");
    const buttons = [...shown.target.querySelectorAll("button")];
    const named = buttons.map((b) => b.getAttribute("aria-label"));
    expect(named).toEqual(["Copy message"]);

    const unnamed = fromRoutine({ id: "r", name: null });
    expect(unnamed.lines()).toContain("Routine");
  });
});
