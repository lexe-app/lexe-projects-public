import { describe, expect, it } from "vitest";
import type {
  ApprovalMode,
  SendMode,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import type { SendWith } from "../lib/device.svelte";
import { composerKey, finePrint, type KeyLike, placeholder } from "./composer";

const key = (overrides: Partial<KeyLike>): KeyLike => ({
  key: "Enter",
  shiftKey: false,
  metaKey: false,
  ctrlKey: false,
  isComposing: false,
  keyCode: 13,
  ...overrides,
});

describe("composerKey", () => {
  const presses: [string, Partial<KeyLike>][] = [
    ["Enter", {}],
    ["Shift+Enter", { shiftKey: true }],
    ["Cmd+Enter", { metaKey: true }],
    ["Ctrl+Enter", { ctrlKey: true }],
    ["Shift+Cmd+Enter", { shiftKey: true, metaKey: true }],
  ];
  /** What each of `presses` does. */
  const table = (sendWith: SendWith, touch: boolean) =>
    Object.fromEntries(
      presses.map(([name, init]) => [
        name,
        composerKey(key(init), { sendWith, touch }),
      ]),
    );

  it("sends on Enter, and breaks the line with Shift", () => {
    expect(table("enter", false)).toEqual({
      Enter: "send",
      "Shift+Enter": "newline",
      "Cmd+Enter": "send",
      "Ctrl+Enter": "send",
      "Shift+Cmd+Enter": "newline",
    });
  });

  it("sends on Cmd+Enter or Ctrl+Enter alone, where that was chosen", () => {
    expect(table("mod-enter", false)).toEqual({
      Enter: "newline",
      "Shift+Enter": "newline",
      "Cmd+Enter": "send",
      "Ctrl+Enter": "send",
      "Shift+Cmd+Enter": "newline",
    });
  });

  describe.each(["enter", "mod-enter"] as const)(
    "with %s chosen",
    (sendWith) => {
      it("breaks the line on a touch screen", () => {
        const does = Object.values(table(sendWith, true));
        expect(new Set(does)).toEqual(new Set(["newline"]));
      });

      it("leaves the Enter that ends an input method's composition", () => {
        const choice = { sendWith, touch: false };
        expect(composerKey(key({ isComposing: true }), choice)).toBeNull();
        // Safari ends a composition with an Enter it doesn't mark as composing.
        expect(composerKey(key({ keyCode: 229 }), choice)).toBeNull();
      });

      it("does nothing on other keys", () => {
        const choice = { sendWith, touch: false };
        const a = { key: "a", keyCode: 65 };
        expect(composerKey(key(a), choice)).toBeNull();
        expect(composerKey(key({ ...a, metaKey: true }), choice)).toBeNull();
        expect(composerKey(key({ key: "Tab", keyCode: 9 }), choice)).toBeNull();
      });
    },
  );
});

describe("finePrint", () => {
  const settings = (mode: ApprovalMode, send: SendMode) =>
    ({ mode, send: { mode: send } }) as SettingsView;

  it("says the agent asks before it changes things, in the ask mode", () => {
    expect(finePrint(settings("ask", "ask"))).toBe(
      "lexe.bot can make mistakes, and asks before it changes things.",
    );
  });

  it("says what still asks, going ahead without asking", () => {
    expect(finePrint(settings("auto", "ask"))).toBe(
      "lexe.bot can make mistakes, and asks before it sends mail or invites.",
    );
    expect(finePrint(settings("auto", "auto"))).toBe(
      "lexe.bot can make mistakes.",
    );
  });

  it("claims no asking until the settings are read", () => {
    expect(finePrint(null)).toBe("lexe.bot can make mistakes.");
  });
});

describe("placeholder", () => {
  it("names the bot written to, or else lexe.bot", () => {
    expect(placeholder(true, "Shopper")).toBe("Reply to Shopper");
    expect(placeholder(false, "Shopper")).toBe("Ask Shopper to do something");
    expect(placeholder(true, null)).toBe("Reply to lexe.bot");
    expect(placeholder(false, null)).toBe("Ask lexe.bot to do something");
  });
});
