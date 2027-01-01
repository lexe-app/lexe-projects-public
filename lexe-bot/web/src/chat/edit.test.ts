// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Block, Intent, RoutineRef } from "../../wasm/lexe_bot_wasm.js";
import { device } from "../lib/device.svelte";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";

const { dispatched } = vi.hoisted(() => ({ dispatched: [] as Intent[] }));
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: Intent) => dispatched.push(intent),
  onAccountGone: () => () => {},
  onChatGone: () => () => {},
  views: { chat: null, models: [], homes: [] },
}));
// The confirmation, as the user agrees to it.
const confirmDialog = vi.hoisted(() =>
  vi.fn(
    async (_: {
      title: string;
      body: string;
      confirmLabel: string;
      danger: boolean;
    }) => true,
  ),
);
vi.mock("../ui/confirm", () => ({ confirmDialog }));

const TOO_LONG =
  "This message is too long. A message can have at most 100,000 characters.";

/** A person's message "Hi", being edited. */
function editing() {
  const block: Block = {
    key: "k",
    at: null,
    content: {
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
    },
  };
  const shown = render(BlockView, {
    block,
    chat: "c1",
    running: false,
    endsTurn: true,
    effectsAfter: () => [],
    effectsAfterMessage: () => [],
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

describe("the keys of an edit", () => {
  afterEach(() => device.setSendWith("enter"));

  /** Presses Enter in the edit's box, and whether the box is left to it. */
  function enter(shown: ReturnType<typeof editing>, init: KeyboardEventInit) {
    const event = new KeyboardEvent("keydown", {
      key: "Enter",
      bubbles: true,
      cancelable: true,
      ...init,
    });
    shown.field()!.dispatchEvent(event);
    flushSync();
    return !event.defaultPrevented;
  }

  it.each([
    ["enter", {}, { shiftKey: true }],
    ["mod-enter", { metaKey: true }, {}],
    ["mod-enter", { ctrlKey: true }, { shiftKey: true }],
  ] as const)(
    "send with %s as chosen: %o, not %o",
    async (choice, sends, breaks) => {
      dispatched.length = 0;
      device.setSendWith(choice);
      const shown = editing();
      shown.type("Hello");
      // The box breaks the line itself.
      expect(enter(shown, breaks)).toBe(true);
      await new Promise((resolve) => setTimeout(resolve));
      expect(dispatched).toEqual([]);

      expect(enter(shown, sends)).toBe(false);
      await until(() => expect(shown.field()).toBeNull());
      expect(dispatched).toEqual([
        { kind: "edit", chat: "c1", node: "n1", text: "Hello" },
      ]);
    },
  );
});

const until = (check: () => void) => vi.waitFor(check, { interval: 5 });

/** Opens the menu labelled `label` in `target`; its items. */
function openMenu(target: Element, label: string): HTMLElement[] {
  target.querySelector<HTMLElement>(`[aria-label="${label}"]`)!.click();
  flushSync();
  return [...target.querySelectorAll<HTMLElement>("[role='menuitem']")];
}

const words = (e: Element) => e.textContent?.trim();

/**
 * The message "Water the plants", which a run of `routine` sent, shown,
 * with `effects` after it.
 */
function fromRoutine(routine: RoutineRef, effects: string[] = []) {
  const block: Block = {
    key: "k",
    at: null,
    content: {
      kind: "user",
      node: "n1",
      text: "Water the plants",
      shown: [
        {
          kind: "paragraph",
          inlines: [{ kind: "text", text: "Water the plants" }],
        },
      ],
      attachments: [],
      mine: false,
      routine,
      continues: false,
      branches: null,
      cost: null,
    },
  };
  return render(BlockView, {
    block,
    chat: "c1",
    running: false,
    endsTurn: true,
    effectsAfter: () => effects,
    effectsAfterMessage: () => [],
    turnMessage: null,
  });
}

beforeEach(() => {
  dispatched.length = 0;
  confirmDialog.mockClear();
});

describe("an edit open when a turn starts", () => {
  it("is sent all the same, as the home stops the turn first", async () => {
    const shown = editing();
    shown.type("Hello");
    shown.set({ running: true });
    expect(shown.send().disabled).toBe(false);
    // As Enter does.
    shown.submit();
    await until(() => expect(shown.field()).toBeNull());
    expect(dispatched).toEqual([
      { kind: "edit", chat: "c1", node: "n1", text: "Hello" },
    ]);
  });
});

describe("the edit box", () => {
  it("grows and shrinks with its text", () => {
    // A line is 20px, and as in a browser, the scroll height is at least
    // the field's own.
    const lines = (field: HTMLTextAreaElement) =>
      20 * field.value.split("\n").length;
    const measure = vi
      .spyOn(HTMLTextAreaElement.prototype, "scrollHeight", "get")
      .mockImplementation(function (this: HTMLTextAreaElement) {
        const set = Number.parseFloat(this.style.height) || 0;
        return Math.max(lines(this), set);
      });
    const shown = editing();
    const height = () => shown.field()?.style.height;
    expect(document.activeElement).toBe(shown.field());
    expect(height()).toBe("20px");

    shown.type("One\nTwo\nThree");
    expect(height()).toBe("60px");
    shown.type("One\nTwo");
    expect(height()).toBe("40px");
    measure.mockRestore();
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

describe("a message's actions", () => {
  it("show on a phone with a tap of the message, and not on a click", () => {
    const block: Block = {
      key: "k",
      at: null,
      content: {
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
      },
    };
    const shown = render(BlockView, {
      block,
      chat: "c1",
      running: false,
      endsTurn: true,
      effectsAfter: () => [],
      effectsAfterMessage: () => [],
    });
    const actions = () => shown.target.querySelector(".actions")!;
    const tap = () => {
      shown.target.querySelector<HTMLElement>(".bubble")!.click();
      flushSync();
    };
    for (const touch of [false, true]) {
      vi.stubGlobal("matchMedia", (query: string) => ({
        matches: touch && query === "(hover: none)",
      }));
      tap();
      expect(actions().classList.contains("shown")).toBe(touch);
    }
    vi.unstubAllGlobals();
  });
});

describe("a message that a routine's run sent", () => {
  it("names the routine, and offers Copy, Edit and a menu of Rewind", () => {
    const shown = fromRoutine({ id: "r", name: "Plants" });
    expect(shown.lines()).toContain("Routine: Plants");
    const buttons = [...shown.target.querySelectorAll("button")];
    const named = buttons.map((b) => b.getAttribute("aria-label"));
    expect(named).toEqual([
      "Copy message",
      "Edit message",
      "More for this message",
    ]);
    const items = openMenu(shown.target, "More for this message");
    expect(items.map(words)).toEqual(["Go back to before this message"]);

    const unnamed = fromRoutine({ id: "r", name: null });
    expect(unnamed.lines()).toContain("Routine");
  });

  it("opens its edit with its text, which sends a new version", async () => {
    const shown = fromRoutine({ id: "r", name: "Plants" });
    shown.target
      .querySelector<HTMLElement>('[aria-label="Edit message"]')!
      .click();
    flushSync();
    const field = () =>
      shown.target.querySelector<HTMLTextAreaElement>(".edit textarea");
    expect(field()?.value).toBe("Water the plants");
    shown.fill(".edit textarea", "Water the ferns");
    shown.submit();
    await until(() => expect(field()).toBeNull());
    expect(dispatched).toEqual([
      { kind: "edit", chat: "c1", node: "n1", text: "Water the ferns" },
    ]);
  });

  it("asks before a rewind past what the agent did, then rewinds", async () => {
    const effects = ["Sent an email to ana@example.com"];
    const shown = fromRoutine({ id: "r", name: "Plants" }, effects);
    openMenu(shown.target, "More for this message")[0].click();
    await until(() =>
      expect(dispatched).toEqual([{ kind: "rewind", chat: "c1", node: "n1" }]),
    );
    expect(confirmDialog).toHaveBeenCalledWith({
      title: "Go back anyway?",
      body:
        "What the agent did after this point stays done: " +
        "Sent an email to ana@example.com.",
      confirmLabel: "Go back",
      danger: false,
    });
  });
});
