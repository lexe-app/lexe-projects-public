import { describe, expect, it } from "vitest";
import type {
  ApprovalMode,
  SendMode,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { composerKey, finePrint, type KeyLike, placeholder } from "./composer";

const key = (overrides: Partial<KeyLike>): KeyLike => ({
  key: "Enter",
  shiftKey: false,
  isComposing: false,
  keyCode: 13,
  ...overrides,
});

describe("composerKey", () => {
  it("sends on Enter", () => {
    expect(composerKey(key({}))).toBe("send");
  });

  it("breaks the line on Shift+Enter", () => {
    expect(composerKey(key({ shiftKey: true }))).toBe("newline");
  });

  it("leaves the Enter that ends an input method's composition", () => {
    expect(composerKey(key({ isComposing: true }))).toBeNull();
    // Safari ends a composition with an Enter it doesn't mark as composing.
    expect(composerKey(key({ keyCode: 229 }))).toBeNull();
  });

  it("breaks the line on Enter on a touch screen", () => {
    expect(composerKey(key({}), { touch: true })).toBe("newline");
  });

  it("does nothing on other keys", () => {
    expect(composerKey(key({ key: "a", keyCode: 65 }))).toBeNull();
    expect(composerKey(key({ key: "Tab", keyCode: 9 }))).toBeNull();
  });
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
