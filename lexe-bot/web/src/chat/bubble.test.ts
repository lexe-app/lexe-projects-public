// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Block, BlockContent, Inline } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";
import { expanded } from "./expanded.svelte";

const { copied } = vi.hoisted(() => ({ copied: [] as string[] }));
vi.mock("../lib/views.svelte", () => ({
  dispatch: () => {},
  onAccountGone: () => () => {},
  onChatGone: () => () => {},
  views: { chat: null, models: [], homes: [] },
}));
vi.mock("../ui/clipboard", () => ({
  copyWithToast: (text: string) => copied.push(text),
}));

const lines = (n: number) =>
  Array.from({ length: n }, (_, i) => `line ${i + 1}`).join("\n");

const plain = (text: string): Inline => ({ kind: "text", text });
const em = (...inlines: Inline[]): Inline => ({ kind: "emphasis", inlines });
const strong = (...inlines: Inline[]): Inline => ({ kind: "strong", inlines });

/** A message of `text`, shown as `inlines`, as the core parses it. */
const user = (text: string, inlines = [plain(text)]): BlockContent => ({
  kind: "user",
  node: "n1",
  text,
  inlines,
  attachments: [],
  mine: true,
  routine: null,
  continues: false,
  branches: null,
  cost: null,
});

/** `content` as a chat's block, shown. */
function show(content: BlockContent) {
  const block: Block = { key: "k", at: null, content };
  const shown = render(BlockView, {
    block,
    chat: "c1",
    running: false,
    endsTurn: true,
    effectsAfter: () => [],
    effectsAfterMessage: () => [],
    turnMessage: null,
  });
  const bubble = () => shown.target.querySelector(".bubble")?.textContent;
  const drawn = () => shown.target.querySelector(".bubble")?.innerHTML;
  const labeled = (label: string) =>
    shown.target.querySelector<HTMLElement>(`[aria-label="${label}"]`)!;
  return { ...shown, bubble, drawn, labeled };
}

beforeEach(() => {
  copied.length = 0;
  expanded.clear();
});

describe("a person's message", () => {
  it("shows whole while short", () => {
    const shown = show(user(lines(40)));
    expect(shown.bubble()).toBe(lines(40));
    expect(shown.text()).not.toContain("Show all");
  });

  it("shows cut while long, all of it once open", () => {
    const text = lines(1_000);
    const shown = show(user(text));
    expect(shown.bubble()).toBe(lines(40));

    shown.click("Show all (1,000 lines)");
    expect(shown.bubble()).toBe(text);
    shown.click("Show less");
    expect(shown.bubble()).toBe(lines(40));
  });

  it("copies and edits all of it, cut or not", () => {
    const text = lines(1_000);
    const shown = show(user(text));
    shown.labeled("Copy message").click();
    expect(copied).toEqual([text]);
    shown.labeled("Edit message").click();
    flushSync();
    expect(shown.target.querySelector("textarea")?.value).toBe(text);
  });

  it("shows cut as it sends", () => {
    const text = "a".repeat(1_000_000);
    const shown = show({
      kind: "pending_send",
      text,
      inlines: [{ kind: "text", text }],
      attachments: [],
      continues: false,
    });
    expect(shown.bubble()).toBe("a".repeat(4_000));
    shown.click("Show all (1 line)");
    expect(shown.bubble()).toBe(text);
  });
});

describe("a person's bold and italics", () => {
  const typed =
    "Plan **three *quiet*\ndays** in `*Lisbon*` [map](https://a.test)";
  const inlines = [
    plain("Plan "),
    strong(plain("three "), em(plain("quiet")), plain("\ndays")),
    plain(" in `*Lisbon*` [map](https://a.test)"),
  ];

  it("show styled, and the rest as typed", () => {
    const shown = show(user(typed, inlines));
    expect(shown.drawn()).toBe(
      "Plan <strong>three <em>quiet</em>\ndays</strong> in `*Lisbon*` [map](https://a.test)",
    );
    shown.labeled("Copy message").click();
    expect(copied).toEqual([typed]);
  });

  it("keep their place as the block changes, so a selection stays", () => {
    const shown = show(user(typed, inlines));
    const text = shown.target.querySelector(".bubble strong")?.firstChild;
    const changed = { ...user(typed, structuredClone(inlines)), mine: false };
    shown.set({ block: { key: "k", at: null, content: changed } });
    expect(shown.target.querySelector(".bubble strong")?.firstChild).toBe(text);
  });

  it("show styled as they send", () => {
    const shown = show({
      kind: "pending_send",
      text: typed,
      inlines,
      attachments: [],
      continues: false,
    });
    expect(shown.drawn()).toContain(
      "<strong>three <em>quiet</em>\ndays</strong>",
    );
  });

  it("are cut where the text is, all of them once open", () => {
    const shown = show(user(`*${lines(50)}*`, [em(plain(lines(50)))]));
    expect(shown.drawn()).toBe(`<em>${lines(40)}</em>`);
    shown.click("Show all (50 lines)");
    expect(shown.drawn()).toBe(`<em>${lines(50)}</em>`);
  });

  it("are cut where the text is, their marks counted", () => {
    const long = "a".repeat(5_000);
    const shown = show(user(`**${long}**`, [strong(plain(long))]));
    expect(shown.drawn()).toBe(`<strong>${"a".repeat(3_998)}</strong>`);
  });
});
