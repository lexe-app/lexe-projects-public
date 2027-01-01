// @vitest-environment happy-dom

import katex from "katex";
import { describe, expect, it, vi } from "vitest";
import type { Inline, MdBlock } from "../../wasm/lexe_bot_wasm.js";
import { filesPath, router } from "../lib/router.svelte";
import { fileLinks } from "./fileLinks";
import {
  type FileLinks,
  MAX_COLOURED,
  markdownText,
  pageUrl,
  renderMarkdown,
  safeUrl,
} from "./markdown";
import { MAX_TEX } from "./math";

// KaTeX draws nothing in quirks mode, which happy-dom, lacking
// `compatMode`, seems to be in.
vi.hoisted(() => {
  Object.defineProperty(document, "compatMode", { value: "CSS1Compat" });
});

const text = (t: string): Inline => ({ kind: "text", text: t });
const para = (...inlines: Inline[]): MdBlock => ({
  kind: "paragraph",
  inlines,
});

function render(blocks: unknown[], files?: FileLinks): HTMLElement {
  const container = document.createElement("div");
  renderMarkdown(
    container,
    blocks as MdBlock[],
    false,
    false,
    undefined,
    files,
  );
  return container;
}

/** Every element `render` may make, and the attributes each may carry. */
const ALLOWED: Record<string, string[]> = {
  DIV: ["class", "tabindex"],
  P: [],
  H3: ["class"],
  H4: ["class"],
  H5: ["class"],
  H6: ["class"],
  BLOCKQUOTE: [],
  UL: [],
  OL: ["start", "class", "aria-label", "style"],
  LI: ["class", "tabindex"],
  INPUT: ["type", "disabled", "checked"],
  SPAN: ["class", "tabindex"],
  BUTTON: ["type", "class", "title", "aria-label", "aria-pressed", "hidden"],
  PRE: ["tabindex", "class"],
  CODE: [],
  TABLE: [],
  THEAD: [],
  TBODY: [],
  TR: [],
  TH: ["class"],
  TD: ["class"],
  HR: [],
  EM: [],
  STRONG: [],
  DEL: [],
  A: ["href", "target", "rel", "aria-label"],
  BR: [],
  SUP: ["class"],
  // A button's icon.
  svg: [
    "aria-hidden",
    "width",
    "height",
    "viewBox",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
  ],
  path: ["d"],
};

/**
 * Fails unless everything under `root` is on the whitelist above, but for
 * KaTeX's drawings, which the math tests check.
 */
function expectInert(root: HTMLElement) {
  for (const element of root.querySelectorAll("*")) {
    if (element.closest(".katex")) continue;
    const allowed = ALLOWED[element.tagName];
    expect(allowed, `<${element.tagName}>`).toBeDefined();
    for (const { name } of element.attributes) {
      expect(allowed, `${element.tagName} ${name}`).toContain(name);
    }
    // A link leaves the page only for the web or mail; a footnote's
    // reference may jump within it.
    const inPage = element.getAttribute("href")?.startsWith("#footnote-");
    if (element instanceof HTMLAnchorElement && !inPage) {
      expect(["http:", "https:", "mailto:"]).toContain(
        new URL(element.href).protocol,
      );
      expect(element.rel).toBe("noopener noreferrer nofollow");
    }
    if (element instanceof HTMLInputElement) {
      expect(element.type).toBe("checkbox");
      expect(element.disabled).toBe(true);
    }
  }
}

describe("renderMarkdown", () => {
  it("renders each kind of block", () => {
    const root = render([
      para(text("Hello")),
      { kind: "heading", level: 1, inlines: [text("Title")] },
      { kind: "heading", level: 6, inlines: [text("Small")] },
      { kind: "quote", blocks: [para(text("Quoted"))] },
      {
        kind: "list",
        start: null,
        items: [
          { checked: null, marker: null, blocks: [para(text("Bullet"))] },
        ],
      },
      {
        kind: "list",
        start: 3,
        items: [{ checked: true, marker: null, blocks: [para(text("Third"))] }],
      },
      { kind: "code", lang: "rust", text: "fn main() {}\n" },
      {
        kind: "table",
        align: ["left", "center", "right", "none"],
        head: [[text("A")], [text("B")], [text("C")], [text("D")]],
        rows: [[[text("1")], [text("2")], [text("3")], [text("4")]]],
      },
      { kind: "rule" },
    ]);
    expect(root.querySelector("p")?.textContent).toBe("Hello");
    // Headings start below the page's and the chat's own.
    expect(root.querySelector("h3.h1")?.textContent).toBe("Title");
    expect(root.querySelector("h6.h6")?.textContent).toBe("Small");
    expect(root.querySelector("blockquote p")?.textContent).toBe("Quoted");
    expect(root.querySelector("ul li")?.textContent).toBe("Bullet");
    expect(root.querySelector("ol")?.getAttribute("start")).toBe("3");
    const box = root.querySelector<HTMLInputElement>("ol li.task input");
    expect(box?.checked).toBe(true);
    expect(root.querySelector(".code-bar span")?.textContent).toBe("rust");
    expect(root.querySelector("pre code")?.textContent).toBe("fn main() {}\n");
    const cells = [...root.querySelectorAll("td")].map((td) => td.className);
    expect(cells).toEqual(["align-left", "align-center", "align-right", ""]);
    expect(root.querySelector("th")?.textContent).toBe("A");
    expect(root.querySelector("hr")).not.toBeNull();
    // The code and the table scroll sideways, each its one child.
    const sideways = [...root.querySelectorAll(".sideways")];
    expect(sideways.map((box) => box.firstElementChild?.tagName)).toEqual([
      "CODE",
      "TABLE",
    ]);
    expect(sideways.every((box) => box.children.length === 1)).toBe(true);
    expectInert(root);
  });

  it("counts the digits of an ordered list's largest number", () => {
    const items = (n: number) =>
      Array.from({ length: n }, () => ({
        checked: null,
        marker: null,
        blocks: [],
      }));
    const root = render([
      { kind: "list", start: 1, items: items(9) },
      { kind: "list", start: 1, items: items(10) },
      { kind: "list", start: 998, items: items(3) },
      { kind: "list", start: null, items: items(12) },
      { kind: "footnotes", notes: Array.from({ length: 12 }, () => []) },
    ]);
    const digits = [...root.children].map((list) =>
      (list as HTMLElement).style.getPropertyValue("--digits"),
    );
    expect(digits).toEqual(["1", "2", "4", "", "2"]);
    expectInert(root);
  });

  it("shows a typed item's number as typed, and nothing that isn't one", () => {
    const item = (marker: unknown) => ({
      checked: null,
      marker: marker as string,
      blocks: [para(text("a"))],
    });
    const root = render([
      { kind: "list", start: 5, items: ["5)", "5)", "0012."].map(item) },
      {
        kind: "list",
        start: 1,
        items: ['1" url(https://a.example) "', "a.", "1", 1, ""].map(item),
      },
      // Set in by the numbers that show, not by a count that doesn't.
      { kind: "list", start: 1, items: Array(10).fill("1.").map(item) },
    ]);
    const styles = [...root.querySelectorAll("li")].map(
      (li) => li.style.listStyleType,
    );
    const typed = ["5)", "5)", "0012."].map((marker) => `"${marker} "`);
    const counted = Array(5).fill("");
    const ones = Array(10).fill('"1. "');
    expect(styles).toEqual([...typed, ...counted, ...ones]);
    const digits = [...root.children].map((list) =>
      (list as HTMLElement).style.getPropertyValue("--digits"),
    );
    expect(digits).toEqual(["4", "1", "1"]);
  });

  it("renders each kind of inline", () => {
    const root = render([
      para(
        text("a "),
        { kind: "code", text: "x < y" },
        { kind: "math", text: "e^{i\\pi}", display: false },
        { kind: "math", text: "x^2", display: true },
        { kind: "emphasis", inlines: [text("em")] },
        { kind: "strong", inlines: [text("strong")] },
        { kind: "strikethrough", inlines: [text("del")] },
        {
          kind: "link",
          url: "https://lexe.app/a?b=c",
          inlines: [text("link")],
        },
        { kind: "soft_break" },
        { kind: "hard_break" },
      ),
    ]);
    const p = root.querySelector("p")!;
    expect(p.querySelector("code")?.textContent).toBe("x < y");
    expect(p.querySelector("span.math:not(.display)")?.textContent).toBe(
      "e^{i\\pi}",
    );
    // Display math scrolls sideways, its source its one child.
    const display = p.querySelector("span.math.display.sideways");
    expect(display?.children).toHaveLength(1);
    expect(display?.firstElementChild?.textContent).toBe("x^2");
    expect(p.querySelector("em")?.textContent).toBe("em");
    expect(p.querySelector("strong")?.textContent).toBe("strong");
    expect(p.querySelector("del")?.textContent).toBe("del");
    const link = p.querySelector("a")!;
    expect(link.href).toBe("https://lexe.app/a?b=c");
    expect(link.target).toBe("_blank");
    expect(p.querySelector("br")).not.toBeNull();
    expectInert(root);
  });

  it("makes nothing that loads or runs from hostile input", () => {
    const html = '<img src=x onerror="alert(1)"><script>alert(2)</script>';
    const root = render([
      para(text(html), { kind: "code", text: html }),
      { kind: "heading", level: "1 onclick=alert(1)", inlines: [text(html)] },
      { kind: "heading", level: 99, inlines: [] },
      { kind: "heading", level: -1, inlines: [] },
      {
        kind: "list",
        start: '1" onload="alert(1)',
        items: [{ checked: "yes", marker: null, blocks: [para(text(html))] }],
      },
      { kind: "code", lang: '"><script>alert(1)</script>', text: html },
      {
        kind: "table",
        align: ["left; background: url(https://evil.example)", "javascript:x"],
        head: [[text(html)]],
        rows: [[[{ kind: "math", text: html, display: "yes" }]]],
      },
      para(
        ...[
          "javascript:alert(1)",
          "JAVASCRIPT:alert(1)",
          " javascript:alert(1)",
          "java\nscript:alert(1)",
          "data:text/html,<script>alert(1)</script>",
          "vbscript:msgbox(1)",
          "file:///etc/passwd",
          "//evil.example",
          "relative/path",
          42,
        ].map((url) => ({ kind: "link", url, inlines: [text("x")] }) as Inline),
      ),
      { kind: "html", html } as unknown as MdBlock,
      para({
        kind: "image",
        url: "https://evil.example/t.png",
      } as unknown as Inline),
      {
        kind: "image",
        url: "https://evil.example/t.png",
      } as unknown as MdBlock,
    ]);
    expectInert(root);
    expect(root.querySelector("a")).toBeNull();
    expect(root.querySelector("img, script, iframe, style")).toBeNull();
    // The markup stays text.
    expect(root.querySelector("p")?.textContent).toContain("<script>");
    expect(root.querySelector(".code-bar span")?.textContent).toBe(
      '"><script>alert(1)</script>',
    );
    expect(root.querySelector("ol")).toBeNull();
    expect(root.querySelector("h3")?.className).toBe("h1");
    expect(root.querySelector("li input")).toBeNull();
  });

  it("stops at a depth, for a tree nested past it", () => {
    let block: MdBlock = para(text("deep"));
    let inline: Inline = text("deep");
    for (let i = 0; i < 2000; i++) {
      block = { kind: "quote", blocks: [block] };
      inline = { kind: "emphasis", inlines: [inline] };
    }
    const root = render([block, para(inline)]);
    expect(root.querySelectorAll("blockquote").length).toBeLessThanOrEqual(11);
    expect(root.querySelectorAll("em").length).toBeLessThanOrEqual(11);
    expect(root.lastElementChild?.textContent).toBe("deep");
    expectInert(root);
  });

  it("keeps the DOM of blocks that didn't change", () => {
    const container = document.createElement("div");
    renderMarkdown(container, [para(text("one")), para(text("two"))]);
    const [first, second] = container.children;
    renderMarkdown(container, [para(text("one")), para(text("two, more"))]);
    expect(container.children[0]).toBe(first);
    expect(container.children[1]).not.toBe(second);
    expect(container.children[1].textContent).toBe("two, more");
    renderMarkdown(container, [para(text("one"))]);
    expect(container.children.length).toBe(1);
    expect(container.children[0]).toBe(first);
  });
});

/** The lines `element` draws: its text, split at each line break. */
function drawnLines(element: Element): string[] {
  const lines = [""];
  for (const node of element.childNodes) {
    if (node.nodeName === "BR") lines.push("");
    else lines[lines.length - 1] += node.textContent;
  }
  return lines;
}

describe("a line break in a paragraph's source", () => {
  const soft: Inline = { kind: "soft_break" };
  const hard: Inline = { kind: "hard_break" };
  const draw = (blocks: MdBlock[], breaks: boolean) => {
    const container = document.createElement("div");
    renderMarkdown(container, blocks, false, breaks);
    return drawnLines(container.querySelector("p, h1, h2, h3, h4, h5, h6")!);
  };
  const counted = [para(text("1"), soft, text("2"), soft, text("3"))];

  it("is drawn as one in a chat, and as a space in a file", () => {
    expect(draw(counted, true)).toEqual(["1", "2", "3"]);
    expect(draw(counted, false)).toEqual(["1 2 3"]);
  });

  it("is drawn as one in a chat's lists and quotes", () => {
    const quoted: MdBlock = { kind: "quote", blocks: counted };
    expect(draw([quoted], true)).toEqual(["1", "2", "3"]);
  });

  // A heading of two lines, as `First⏎second⏎===` is. A table's cell is on
  // one line of its source, so it has no line break to draw.
  it("is drawn as one in a chat's heading, and as a space in a file's", () => {
    const inlines = [text("First"), soft, text("second")];
    const titled: MdBlock[] = [{ kind: "heading", level: 1, inlines }];
    expect(draw(titled, true)).toEqual(["First", "second"]);
    expect(draw(titled, false)).toEqual(["First second"]);
  });

  it("is a hard break's in both", () => {
    const broken = [para(text("a"), hard, text("b"))];
    expect(draw(broken, true)).toEqual(["a", "b"]);
    expect(draw(broken, false)).toEqual(["a", "b"]);
  });

  it("copies as written", () => {
    expect(markdownText(counted)).toBe("1\n2\n3");
  });
});

describe("code in colour", () => {
  const code = (lang: string | null, text: string): MdBlock => ({
    kind: "code",
    lang,
    text,
  });
  /** The classes a code block's spans may carry. */
  const CLASSES = [
    "tok-keyword",
    "tok-string",
    "tok-number",
    "tok-title",
    "tok-name",
    "tok-comment",
    "tok-meta",
  ];
  /** Each coloured token of `root`'s code: its class and its text. */
  const tokens = (root: Element) =>
    [...root.querySelectorAll("pre code span[class]")].map((span) => [
      span.className,
      span.textContent,
    ]);
  /** `blocks`, rendered once the highlighter has coloured their code. */
  async function coloured(...blocks: MdBlock[]) {
    const root = render(blocks);
    await vi.waitFor(() => expect(tokens(root)).not.toEqual([]));
    return root;
  }

  it("colours a language it knows, by its name or an alias", async () => {
    const root = await coloured(
      code("rust", 'fn main() {\n    let x = "hi"; // a comment\n}\n'),
      code("PY", "def f():\n    return 42\n"),
    );
    expect(tokens(root.children[0])).toEqual([
      ["tok-keyword", "fn"],
      ["tok-title", "main"],
      ["tok-keyword", "let"],
      ["tok-name", "x"],
      ["tok-string", '"hi"'],
      ["tok-comment", "// a comment"],
    ]);
    expect(tokens(root.children[1])).toContainEqual(["tok-number", "42"]);
    // The text, the label and the copy button are as before.
    expect(root.querySelector("pre code")?.textContent).toBe(
      'fn main() {\n    let x = "hi"; // a comment\n}\n',
    );
    expect(root.querySelector(".code-bar span")?.textContent).toBe("rust");
  });

  it("keeps markup as text, in spans of its own classes", async () => {
    const html =
      '<script>alert(1)</script><img src=x onerror="alert(2)">' +
      '<a href="javascript:alert(3)" style="color: red">x</a>';
    const root = await coloured(code("html", html), code("js", html));
    for (const block of root.querySelectorAll("pre code")) {
      expect(block.textContent).toBe(html);
      for (const element of block.querySelectorAll("*")) {
        expect(element.tagName).toBe("SPAN");
        expect([...element.attributes].map((a) => a.name)).toEqual(["class"]);
        expect(CLASSES).toContain(element.className);
      }
    }
    expect(root.querySelector("script, img, a, [style]")).toBeNull();
    expectInert(root);
  });

  it("leaves plain an unknown language, none, or a long block", async () => {
    // Once the highlighter is loaded, so that it would colour each at once.
    await coloured(code("rust", "fn main() {}"));
    const long = "let x = 1;\n".repeat(MAX_COLOURED / 10);
    const root = render([
      code("klingon", "fn main() {}"),
      code(null, "fn main() {}"),
      code("", "fn main() {}"),
      code("rust", `${long}fn`),
    ]);
    // Coloured from its text alone, it would be past the bound.
    expect(long.length + 2).toBeGreaterThan(MAX_COLOURED);
    expect(root.querySelectorAll("pre code span")).toHaveLength(0);
    expect(root.lastElementChild?.querySelector("code")?.textContent).toBe(
      `${long}fn`,
    );
  });

  it("colours a streaming reply's last block once it is done", async () => {
    await coloured(code("rust", "fn main() {}"));
    const container = document.createElement("div");
    const done = code("rust", "fn one() {}");
    renderMarkdown(container, [done, code("rust", "fn tw")], true);
    renderMarkdown(container, [done, code("rust", "fn two() {}")], true);
    const [first, second] = container.children;
    expect(tokens(first)).not.toEqual([]);
    expect(tokens(second)).toEqual([]);

    renderMarkdown(container, [done, code("rust", "fn two() {}")], false);
    expect(container.children[0]).toBe(first);
    expect(tokens(container.children[1])).toEqual([
      ["tok-keyword", "fn"],
      ["tok-title", "two"],
    ]);
  });
});

describe("footnotes", () => {
  const ref = (number: number, url: string | null = null): Inline => ({
    kind: "footnote_ref",
    number,
    url,
  });
  const link = (url: string, shown: string): Inline => ({
    kind: "link",
    url,
    inlines: [text(shown)],
  });
  const source = "https://a.example/page";
  const blocks: MdBlock[] = [
    para(text("Mild"), ref(1, source), text(" and dry"), ref(2)),
    {
      kind: "footnotes",
      notes: [
        [para(link(source, "a.example/page"))],
        [para(text("Counted in "), link("https://b.example", "the normals"))],
      ],
    },
  ];

  it("raises each reference's number, and lists the notes at the end", () => {
    const root = render(blocks);
    const refs = root.querySelectorAll<HTMLAnchorElement>("sup.footnote-ref a");
    expect([...refs].map((a) => a.textContent)).toEqual(["1", "2"]);
    expect(refs[0].getAttribute("aria-label")).toBe("Footnote 1");

    // A note that is only a link: its reference opens the link.
    expect(refs[0].href).toBe(source);
    expect(refs[0].target).toBe("_blank");
    // Another: its reference jumps to it.
    expect(refs[1].getAttribute("href")).toBe("#footnote-2");

    const notes = root.querySelector("ol.footnotes")!;
    expect(root.lastElementChild).toBe(notes);
    expect([...notes.children].map((li) => li.textContent)).toEqual([
      "a.example/page",
      "Counted in the normals",
    ]);
    expect(notes.querySelector("a")?.href).toBe(source);
    expectInert(root);
  });

  it("jumps to a note from its reference", () => {
    const root = render(blocks);
    document.body.append(root);
    const note = root.querySelectorAll("ol.footnotes > li")[1];
    root.querySelectorAll<HTMLElement>("sup.footnote-ref a")[1].click();
    expect(document.activeElement).toBe(note);
    root.remove();
  });

  it("puts a comma between adjacent references", () => {
    const root = render([para(text("Wet"), ref(1), ref(3))]);
    expect(root.textContent).toBe("Wet1,3");
  });

  it("is only a number inside a link", () => {
    const root = render([
      para({ kind: "link", url: source, inlines: [text("x"), ref(1)] }),
    ]);
    expect(root.querySelectorAll("a").length).toBe(1);
    expect(root.querySelector("a sup.footnote-ref")?.textContent).toBe("1");
    expectInert(root);
  });

  it("makes no link of a refused URL", () => {
    const root = render([para(ref(1, "javascript:alert(1)"))]);
    expect(root.querySelector("a")?.getAttribute("href")).toBe("#footnote-1");
    expectInert(root);
  });

  it("copies as markdown", () => {
    expect(markdownText(blocks)).toBe(
      "Mild[^1] and dry[^2]\n\n" +
        "[^1]: [a.example/page](https://a.example/page)\n" +
        "[^2]: Counted in [the normals](https://b.example)",
    );
  });
});

describe("an image in a reply", () => {
  // The core gives `![tracker](https://evil.example/t.png)` as a link to the
  // image, labelled with its alt text, and an unsafe one as the text alone.
  const image = (url: string): Inline => ({
    kind: "link",
    url,
    inlines: [text("tracker")],
  });

  it("is a link labelled with its alt text, and loads nothing", () => {
    const root = render([para(image("https://evil.example/t.png"))]);
    const link = root.querySelector("a")!;
    expect(link.href).toBe("https://evil.example/t.png");
    expect(link.textContent).toBe("tracker");
    expect(
      root.querySelector("img, picture, source, object, embed"),
    ).toBeNull();
    expectInert(root);
  });

  it("is its alt text in a link around it, as a badge is", () => {
    const badge: Inline = {
      kind: "link",
      url: "https://lexe.app",
      inlines: [image("https://evil.example/badge.svg")],
    };
    const root = render([para(badge)]);
    const links = root.querySelectorAll("a");
    expect(links.length).toBe(1);
    expect(links[0].href).toBe("https://lexe.app/");
    expect(links[0].textContent).toBe("tracker");
    expectInert(root);
  });
});

describe("a link to a file on the computer", () => {
  const link = (path: string, folder = false, label = "it"): Inline => ({
    kind: "file",
    path,
    folder,
    inlines: label ? [text(label)] : [],
  });
  const links = fileLinks("h", "/chat/c#b");

  it("opens Files at the file, or at the folder, with its icon", () => {
    const root = render(
      [
        para(
          link("~/My notes/a&b.md", false, "a"),
          link("~/notes", true, "notes"),
          link("/", true, "all"),
          link("~/b.md", false, ""),
          link("~/site/index.html", false, "site"),
        ),
      ],
      links,
    );
    const all = [...root.querySelectorAll("a")];
    expect(all.map((a) => a.getAttribute("href"))).toEqual([
      filesPath("h", "~/My notes", "~/My notes/a&b.md"),
      filesPath("h", "~/notes"),
      filesPath("h", "/"),
      filesPath("h", "~", "~/b.md"),
      filesPath("h", "~/site", "~/site/index.html"),
    ]);
    // Without a label, as an image's may be, it shows its path.
    expect(all.map((a) => a.textContent)).toEqual([
      "a",
      "notes",
      "all",
      "~/b.md",
      "site",
    ]);
    // A file, a folder and a page each have an icon of their own.
    const icons = all.map((a) => a.querySelector("svg")?.innerHTML);
    expect(icons[0]).toBeTruthy();
    expect(new Set([icons[0], icons[1], icons[4]]).size).toBe(3);
    expect(icons[3]).toBe(icons[0]);
    expect(all.some((a) => a.hasAttribute("target"))).toBe(false);
  });

  it("follows a click in place, with the way back", () => {
    const root = render([para(link("~/notes/a.md"))], links);
    root.querySelector("a")!.click();
    const path = filesPath("h", "~/notes", "~/notes/a.md");
    expect(router.path + router.search).toBe(path);
    expect(router.back).toBe("/chat/c#b");
  });

  it("is its text without a place to open, or in a link", () => {
    const root = render([para(text("see "), link("~/a.md"))]);
    expect(root.querySelector("a, svg")).toBeNull();
    expect(root.textContent).toBe("see it");

    const outer: Inline = {
      kind: "link",
      url: "https://lexe.app",
      inlines: [link("~/a.md")],
    };
    const nested = render([para(outer)], links);
    expect(nested.querySelectorAll("a")).toHaveLength(1);
    expect(nested.querySelector("svg")).toBeNull();
    expect(nested.textContent).toBe("it");
  });

  it("never leads off Files, whatever its path", () => {
    const paths = [
      "//evil.example/x",
      "https://evil.example/x",
      "javascript:alert(1)",
      "\\\\evil.example",
      "../../settings",
      "~/a?file=b&trash#c",
    ];
    for (const path of paths) {
      for (const folder of [false, true]) {
        const root = render([para(link(path, folder))], links);
        const a = root.querySelector("a")!;
        expect(a.getAttribute("href")).toMatch(/^\/files\/h\?(path|file)=/);
        const url = new URL(a.getAttribute("href")!, "https://lexe.bot");
        expect(url.origin + url.pathname).toBe("https://lexe.bot/files/h");
        expect(url.hash).toBe("");
        expect(url.searchParams.has("trash")).toBe(false);
        expect(url.searchParams.get(folder ? "path" : "file")).toBe(path);
      }
    }
  });

  it("is drawn anew once it opens elsewhere", () => {
    const container = document.createElement("div");
    const blocks = [para(link("~/a.md"))];
    const draw = (files?: FileLinks) =>
      renderMarkdown(container, blocks, false, true, undefined, files);
    draw();
    expect(container.querySelector("a")).toBeNull();
    draw(links);
    const drawn = container.querySelector("a");
    expect(drawn).not.toBeNull();
    draw(links);
    expect(container.querySelector("a")).toBe(drawn);
  });

  it("copies as a link to its path, which parses back to it", () => {
    const copied = (inline: Inline) => markdownText([para(inline)]);
    expect(copied(link("~/a.md"))).toBe("[it](~/a.md)");
    expect(copied(link("~/notes", true))).toBe("[it](~/notes/)");
    expect(copied(link("~", true))).toBe("[it](~)");
    expect(copied(link("/", true))).toBe("[it](/)");
    expect(copied(link("~/My notes/a.md"))).toBe("[it](<~/My notes/a.md>)");
    // Only a `%` that the core would decode with what follows it.
    expect(copied(link("~/100%.md"))).toBe("[it](~/100%.md)");
    expect(copied(link("~/a%20b.md"))).toBe("[it](~/a%2520b.md)");
    expect(copied(link("~/b.md", false, ""))).toBe("[](~/b.md)");
  });
});

describe("safeUrl", () => {
  it("keeps web and mail links only", () => {
    expect(safeUrl("https://lexe.app")).toBe("https://lexe.app/");
    expect(safeUrl("mailto:hi@example.com")).toBe("mailto:hi@example.com");
    expect(safeUrl("javascript:alert(1)")).toBeNull();
    expect(safeUrl("data:text/plain,hi")).toBeNull();
    expect(safeUrl("/relative")).toBeNull();
    expect(safeUrl(undefined)).toBeNull();
  });

  it("keeps no web link to a host other than the one it reads as", () => {
    expect(safeUrl("https://a@b.example/")).toBeNull();
    expect(safeUrl("https://bank.example\\@evil.example/")).toBeNull();
    expect(safeUrl("https:/\t/bank.example@evil.example/")).toBeNull();
    expect(safeUrl("https://b.example/@a")).toBe("https://b.example/@a");
  });

  it("keeps only a web page's address as a page's", () => {
    expect(pageUrl("https://lexe.app")).toBe("https://lexe.app/");
    expect(pageUrl("mailto:hi@example.com")).toBeNull();
    expect(pageUrl("https://a@b.example/")).toBeNull();
  });
});

describe("markdownText", () => {
  it("reads as markdown", () => {
    const blocks: MdBlock[] = [
      { kind: "heading", level: 2, inlines: [text("Plan")] },
      para(text("Do "), { kind: "strong", inlines: [text("this")] }),
      {
        kind: "list",
        start: 1,
        items: [
          { checked: null, marker: null, blocks: [para(text("one"))] },
          { checked: true, marker: null, blocks: [para(text("two"))] },
        ],
      },
      { kind: "code", lang: "sh", text: "ls\n" },
    ];
    expect(markdownText(blocks)).toBe(
      "## Plan\n\nDo this\n\n1. one\n2. [x] two\n\n```sh\nls\n```",
    );
  });

  it("copies a link as markdown that parses back to it", () => {
    const link = (url: string, shown: string): Inline => ({
      kind: "link",
      url,
      inlines: [text(shown)],
    });
    const bare = "https://a.example/x";
    const blocks = [
      para(
        link(bare, bare),
        text(" "),
        link("https://a.example/a_(b)", "a ](b) [c] \\"),
        text(" "),
        link("https://a.example/a b(c\\d<e>", "x"),
        text(" "),
        link("https://a.example/a\nb", "y"),
        text(" "),
        link("https://a.example/end.", "https://a.example/end."),
        text(" "),
        link("mailto:x@a.example", "mailto:x@a.example"),
      ),
    ];
    expect(markdownText(blocks)).toBe(
      "https://a.example/x " +
        "[a \\](b) \\[c\\] \\\\](https://a.example/a_(b)) " +
        "[x](<https://a.example/a b(c\\\\d\\<e\\>>) " +
        "[y](<https://a.example/a%0Ab>) " +
        "[https://a.example/end.](https://a.example/end.) " +
        "[mailto:x@a.example](mailto:x@a.example)",
    );
  });
});

describe("math", () => {
  const math = (tex: string, display = false): Inline => ({
    kind: "math",
    text: tex,
    display,
  });
  /** `inlines`, rendered in a paragraph once KaTeX has drawn one. */
  async function drawn(...inlines: Inline[]) {
    const root = render([para(...inlines)]);
    await vi.waitFor(() => expect(root.querySelector(".drawn")).not.toBeNull());
    return root;
  }
  /** Fails unless each of `tex` is left as its source, once KaTeX loads. */
  async function expectRefused(...tex: string[]) {
    await drawn(math("x"));
    const root = render([para(...tex.map((t) => math(t)))]);
    const spans = [...root.querySelectorAll(".math")];
    expect(spans.map((span) => span.textContent)).toEqual(tex);
    expect(root.querySelector(".drawn, .katex")).toBeNull();
  }

  it("draws a formula, inline or display, with MathML to read out", async () => {
    const root = await drawn(
      text("a "),
      math("x^2"),
      math("\\frac{1}{2}", true),
    );
    const [inline, display] = root.querySelectorAll(".math");
    expect(inline.className).toBe("math drawn");
    expect(inline.querySelector(".katex-display")).toBeNull();
    expect(display.className).toBe("math display sideways drawn");
    expect(display.getAttribute("tabindex")).toBe("0");
    expect(display.children).toHaveLength(1);
    expect(display.firstElementChild?.className).toBe("katex-display");
    const tex = [...root.querySelectorAll("math annotation")].map(
      (annotation) => annotation.textContent,
    );
    expect(tex).toEqual(["x^2", "\\frac{1}{2}"]);
    for (const shown of root.querySelectorAll(".katex-html")) {
      expect(shown.getAttribute("aria-hidden")).toBe("true");
    }
  });

  it("draws only KaTeX's own elements, with no colour", async () => {
    const root = await drawn(
      math('<img src=x onerror="alert(1)"><script>alert(2)</script>'),
      math("\\phantom{x} y \\rule{1em}{1em} \\Huge z \\kern{20em}"),
      math("\\int_0^\\infty e^{-x^2}\\,dx = \\frac{\\sqrt{\\pi}}{2}", true),
    );
    expect(root.querySelectorAll(".drawn")).toHaveLength(3);
    expect(
      root.querySelector("img, script, a, [href], [src], [id]"),
    ).toBeNull();
    for (const element of root.querySelectorAll("[style]")) {
      const style = element.getAttribute("style") ?? "";
      expect(style).not.toMatch(/color\s*:(?!\s*transparent)/);
    }
  });

  it("draws a formula's colour commands, without the colour", async () => {
    const coloured = [
      ["\\textcolor{red}{x + y}^2", "{x + y}^2"],
      ["a \\color{blue} b", "a b"],
      ["\\colorbox{red}{a b}", "\\text{a b}"],
      ["\\fcolorbox{red}{blue}{a b}", "\\text{a b}"],
      ["\\red{x}", "{x}"],
    ];
    const root = await drawn(...coloured.flat().map((tex) => math(tex)));
    const shown = [...root.querySelectorAll(".katex-html")].map(
      (html) => html.innerHTML,
    );
    expect(shown).toHaveLength(coloured.length * 2);
    // Each as its TeX without the colour draws.
    for (let i = 0; i < shown.length; i += 2) {
      expect(shown[i]).toBe(shown[i + 1]);
    }
  });

  it("leaves as its source a formula naming a link or HTML", () =>
    expectRefused(
      "\\href{https://evil.example}{x}",
      "\\url{https://evil.example}",
      "\\includegraphics{https://evil.example/a.png}",
      "\\htmlClass{a}{x}",
      "\\htmlId{a}{x}",
      "\\htmlStyle{color: red}{x}",
      "\\htmlData{a=b}{x}",
    ));

  it("leaves as its source a formula it can't draw, or too far", () =>
    expectRefused(
      "\\frac{1",
      "\\unknown",
      "x % a comment hiding the rest",
      "\\kern-1000em x",
      "\\raisebox{-200em}{x}",
      "x".repeat(MAX_TEX + 1),
    ));

  it("draws a length under 100em either way, and no longer", async () => {
    const root = await drawn(
      math("a \\kern{99em} b"),
      math("a \\kern{-99em} b"),
    );
    expect(root.querySelectorAll(".drawn")).toHaveLength(2);
    await expectRefused("a \\kern{100em} b", "a \\kern{-100em} b");
  });

  it("keeps a display formula's drawing apart from an inline one's", async () => {
    // Inline TeX `$x`, which KaTeX refuses, and display TeX `x` once shared
    // a key, in either order.
    await drawn(math("x_{key}", true));
    expect(render([para(math("$x_{key}"))]).querySelector(".drawn")).toBeNull();
    expect(render([para(math("$y_{key}"))]).querySelector(".drawn")).toBeNull();
    const display = render([para(math("y_{key}", true))]);
    expect(display.querySelector(".drawn")).not.toBeNull();
  });

  it("draws a formula however long it takes, and keeps the drawing", async () => {
    await drawn(math("x"));
    // A second passes between any two readings of the clock.
    let now = 0;
    const clock = vi
      .spyOn(performance, "now")
      .mockImplementation(() => (now += 1000));
    const draws = vi.spyOn(katex, "render");
    const roots = [0, 1].map(() => render([para(math("y_{slow}"))]));
    expect(draws).toHaveBeenCalledTimes(1);
    clock.mockRestore();
    draws.mockRestore();
    for (const root of roots) {
      expect(root.querySelector(".math")?.className).toBe("math drawn");
    }
  });

  it("leaves as its source a formula that defines a macro", async () => {
    await expectRefused(
      "\\def\\a{\\a\\a}\\a",
      "\\gdef\\a#1{#1#1}\\a{x}",
      "\\global\\def\\a{x}\\a",
      "\\edef\\a{x}\\a",
      "\\xdef\\a{x}\\a",
      "\\let\\a=x\\a",
      "\\futurelet\\a\\a x",
      "\\newcommand{\\a}{x}\\a",
      "\\renewcommand{\\frac}{x}\\frac",
      "\\providecommand{\\a}{x}\\a",
      "\\@secondoftwo{x}{y}",
    );
    // `\tag` defines a macro of KaTeX's own, which the formula can't name.
    await drawn(math("x \\tag{1}", true));
    const tagged = render([para(math("x \\tag{1} \\df@tag", true))]);
    expect(tagged.querySelector(".drawn, .katex")).toBeNull();
  });

  it("draws a streaming reply's formulas, each once", async () => {
    await drawn(math("x"));
    const draws = vi.spyOn(katex, "render");
    const container = document.createElement("div");
    const done = para(math("a_{done}"));
    for (const tail of ["", " and", " and more"]) {
      const streaming = para(math("b_{streaming}"), text(tail));
      renderMarkdown(container, [done, streaming], true);
      expect(container.querySelectorAll(".drawn")).toHaveLength(2);
    }
    expect(draws).toHaveBeenCalledTimes(2);
    draws.mockRestore();
  });

  it("copies as markdown, between $ or $$", () => {
    const blocks = [
      para(text("If "), math(" x^2 "), text(" then")),
      para(math("\\frac{1}{2}\n", true)),
    ];
    expect(markdownText(blocks)).toBe("If $x^2$ then\n\n$$\\frac{1}{2}$$");
  });

  it("copies a selection with each formula in it whole, as markdown", async () => {
    const root = await drawn(
      text("If "),
      math("x^2"),
      text(" then "),
      math("y", true),
    );
    document.body.append(root);
    // From inside the first formula to the end of the second.
    const range = document.createRange();
    const glyph = root.querySelector(".katex-html .mord");
    range.setStart(glyph!.firstChild!, 0);
    range.setEndAfter(root.querySelector(".math.display")!);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(range);
    const event = new ClipboardEvent("copy", {
      clipboardData: new DataTransfer(),
      cancelable: true,
    });
    document.dispatchEvent(event);
    root.remove();
    expect(event.defaultPrevented).toBe(true);
    expect(event.clipboardData?.getData("text/plain")).toBe("$x^2$ then $$y$$");
    expect(event.clipboardData?.getData("text/html")).not.toMatch(/katex/);
  });
});
