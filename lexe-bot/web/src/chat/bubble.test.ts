// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Block,
  BlockContent,
  Inline,
  MdBlock,
} from "../../wasm/lexe_bot_wasm.js";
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

const line = (...inlines: Inline[]): MdBlock => ({
  kind: "paragraph",
  inlines,
});
const quote = (...blocks: MdBlock[]): MdBlock => ({ kind: "quote", blocks });

/** A message of `text`, shown as `shown`, as the core parses it. */
const user = (text: string, shown = [line(plain(text))]): BlockContent => ({
  kind: "user",
  node: "n1",
  text,
  shown,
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
      shown: [line(plain(text))],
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
  const blocks = [
    line(
      plain("Plan "),
      strong(plain("three "), em(plain("quiet")), plain("\ndays")),
      plain(" in `*Lisbon*` [map](https://a.test)"),
    ),
  ];

  it("show styled, and the rest as typed", () => {
    const shown = show(user(typed, blocks));
    expect(shown.drawn()).toBe(
      "<p>Plan <strong>three <em>quiet</em>\ndays</strong> in `*Lisbon*` [map](https://a.test)</p>",
    );
    shown.labeled("Copy message").click();
    expect(copied).toEqual([typed]);
  });

  it("keep their place as the block changes, so a selection stays", () => {
    const shown = show(user(typed, blocks));
    const text = shown.target.querySelector(".bubble strong")?.firstChild;
    const changed = { ...user(typed, structuredClone(blocks)), mine: false };
    shown.set({ block: { key: "k", at: null, content: changed } });
    expect(shown.target.querySelector(".bubble strong")?.firstChild).toBe(text);
  });

  it("show styled as they send", () => {
    const shown = show({
      kind: "pending_send",
      text: typed,
      shown: blocks,
      attachments: [],
      continues: false,
    });
    expect(shown.drawn()).toContain(
      "<strong>three <em>quiet</em>\ndays</strong>",
    );
  });

  it("are cut where the text is, all of them once open", () => {
    const shown = show(user(`*${lines(50)}*`, [line(em(plain(lines(50))))]));
    expect(shown.drawn()).toBe(`<p><em>${lines(40)}</em></p>`);
    shown.click("Show all (50 lines)");
    expect(shown.drawn()).toBe(`<p><em>${lines(50)}</em></p>`);
  });

  it("are cut where the text is, their marks counted", () => {
    const long = "a".repeat(5_000);
    const shown = show(user(`**${long}**`, [line(strong(plain(long)))]));
    expect(shown.drawn()).toBe(`<p><strong>${"a".repeat(3_998)}</strong></p>`);
  });
});

describe("a person's quotes", () => {
  const typed = "Before\n> **Quoted**\n> > again\n\n\nAfter";
  const blocks = [
    line(plain("Before")),
    quote(line(strong(plain("Quoted"))), quote(line(plain("again")))),
    line(plain("\n\nAfter")),
  ];
  const drawn =
    "<p>Before</p>" +
    "<blockquote><p><strong>Quoted</strong></p>" +
    "<blockquote><p>again</p></blockquote></blockquote>" +
    "<p>\n\nAfter</p>";

  it("show as quotes, once sent and as they send, and copy as typed", () => {
    const shown = show(user(typed, blocks));
    expect(shown.drawn()).toBe(drawn);
    shown.labeled("Copy message").click();
    expect(copied).toEqual([typed]);
    shown.labeled("Edit message").click();
    flushSync();
    expect(shown.target.querySelector("textarea")?.value).toBe(typed);

    const pending = show({
      kind: "pending_send",
      text: typed,
      shown: blocks,
      attachments: [],
      continues: false,
    });
    expect(pending.drawn()).toBe(drawn);
  });

  it("have each blank line beside them, and in them, drawn as one", () => {
    // "> a\n>\n\n> b\n\n\n> c", two blank lines after the second quote.
    const shown = show(
      user("> a\n>\n\n> b\n\n\n> c", [
        quote(line(plain("a\n"))),
        line(),
        quote(line(plain("b"))),
        line(plain("\n")),
        quote(line(plain("c"))),
      ]),
    );
    // A break at a paragraph's end gives its last line, blank, its height.
    expect(shown.drawn()).toBe(
      "<blockquote><p>a\n<br></p></blockquote>" +
        "<p><br></p>" +
        "<blockquote><p>b</p></blockquote>" +
        "<p>\n<br></p>" +
        "<blockquote><p>c</p></blockquote>",
    );
  });

  it("leave a blank line at the message's end undrawn, as text does", () => {
    const shown = show(user("> a\n", [quote(line(plain("a"))), line()]));
    expect(shown.drawn()).toBe("<blockquote><p>a</p></blockquote><p></p>");
  });

  it("are cut where the text is, all of them once open", () => {
    const quoted = lines(50).replace(/^/gm, "> ");
    const shown = show(user(quoted, [quote(line(plain(lines(50))))]));
    const cut = (n: number) => `<blockquote><p>${lines(n)}</p></blockquote>`;
    expect(shown.drawn()).toBe(cut(40));
    shown.click("Show all (50 lines)");
    expect(shown.drawn()).toBe(cut(50));
  });
});

describe("a person's lists", () => {
  const item = (marker: string | null, ...blocks: MdBlock[]) => ({
    checked: null,
    marker,
    blocks,
  });
  const typed = "To do\n- **Pack**\n  - Socks\n- \n\n2) Fly\n2) Land";
  const blocks: MdBlock[] = [
    line(plain("To do")),
    {
      kind: "list",
      start: null,
      items: [
        item(null, line(strong(plain("Pack"))), {
          kind: "list",
          start: null,
          items: [item(null, line(plain("Socks")))],
        }),
        item(null, line(plain("\n"))),
      ],
    },
    {
      kind: "list",
      start: 2,
      items: [item("2)", line(plain("Fly"))), item("2)", line(plain("Land")))],
    },
  ];

  it("show as lists, once sent and as they send, and copy as typed", () => {
    const shown = show(user(typed, blocks));
    const bubble = shown.target.querySelector(".bubble")!;
    const items = (list: Element) =>
      [...list.children].map((li) => li.textContent);
    const [bullets, numbers] = bubble.querySelectorAll(":scope > :is(ul, ol)");
    expect(items(bullets!)).toEqual(["PackSocks", "\n"]);
    expect(items(bullets!.querySelector("ul")!)).toEqual(["Socks"]);
    expect(items(numbers!)).toEqual(["Fly", "Land"]);
    const markers = [...numbers!.querySelectorAll("li")].map(
      (li) => li.style.listStyleType,
    );
    expect(markers).toEqual(['"2) "', '"2) "']);
    // An item with nothing in it is still a line tall.
    expect(bullets!.lastElementChild!.innerHTML).toBe("<p>\n<br></p>");

    shown.labeled("Copy message").click();
    expect(copied).toEqual([typed]);
    shown.labeled("Edit message").click();
    flushSync();
    expect(shown.target.querySelector("textarea")?.value).toBe(typed);

    const pending = show({
      kind: "pending_send",
      text: typed,
      shown: blocks,
      attachments: [],
      continues: false,
    });
    expect(pending.drawn()).toBe(bubble.innerHTML);
  });

  it("are cut where the text is, all of them once open", () => {
    const text = lines(50).replace(/^/gm, "- ");
    const items = lines(50)
      .split("\n")
      .map((each) => item(null, line(plain(each))));
    const shown = show(user(text, [{ kind: "list", start: null, items }]));
    const count = () => shown.target.querySelectorAll(".bubble li").length;
    expect(count()).toBe(40);
    shown.click("Show all (50 lines)");
    expect(count()).toBe(50);
  });
});
