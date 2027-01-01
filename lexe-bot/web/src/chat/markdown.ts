/**
 * Renders the core's parsed markdown to DOM, node by node. Text only ever
 * becomes text nodes, never HTML; links keep only `http`, `https` and
 * `mailto` URLs, or for a path on the chat's computer, the address in Files
 * that the caller makes of it; nothing from a message names an element, an
 * attribute or a style, but for the number of an item that a person typed,
 * which is checked to be one. The core already makes the tree safe, and this
 * holds even for a tree that isn't. Code is coloured by `./highlight`, loaded
 * once a code block shows, by the same rules. Math is drawn by `./math`, loaded
 * once a formula shows, in KaTeX's own elements, classes and styles, which a
 * formula's TeX picks among within the bounds that `./math` sets.
 */

import type {
  Align,
  Inline,
  ListItem,
  MdBlock,
} from "../../wasm/lexe_bot_wasm.js";
import { iconElement } from "../ui/icons";

const WEB_SCHEMES = new Set(["http:", "https:"]);
const SAFE_SCHEMES = new Set([...WEB_SCHEMES, "mailto:"]);

/** `url`, if a link may go there, with a scheme of `schemes`. */
export function safeUrl(url: unknown, schemes = SAFE_SCHEMES): string | null {
  if (typeof url !== "string") return null;
  try {
    const parsed = new URL(url);
    if (!schemes.has(parsed.protocol)) return null;
    const web = WEB_SCHEMES.has(parsed.protocol);
    return web && misleads(url, parsed) ? null : parsed.href;
  } catch {
    return null;
  }
}

/** `url`, if it is a web page's address that a link may go to. */
export function pageUrl(url: unknown): string | null {
  return safeUrl(url, WEB_SCHEMES);
}

/**
 * Whether web address `url`, parsed as `parsed`, opens a host other than the
 * one it reads as. Userinfo makes a browser do so, as
 * `https://bank.example@evil.example` opens `evil.example`, and so does a `\`
 * before the path. A browser drops tabs and line breaks before it parses, so
 * they can hide either from the text, and an address holding one is refused.
 * The core's `safe_url` applies the same rule to a reply's links.
 */
function misleads(url: string, parsed: URL): boolean {
  if (parsed.username || parsed.password || !parsed.host) return true;
  if (/[\t\n\r]/.test(url)) return true;
  const rest = url.slice(url.indexOf(":") + 1).replace(/^[/\\]+/, "");
  return /^[^/?#]*[@\\]/.test(rest);
}

/** How links to files on the chat's computer open. */
export interface FileLinks {
  /** The app's address for the file, or the `folder`, at `path`. */
  href(path: string, folder: boolean): string;
  /** Follows click `e` on a link to the file, or the `folder`, at `path`. */
  follow(e: MouseEvent, path: string, folder: boolean): void;
  /** Whether the file at `path` opens as a page. */
  page(path: string): boolean;
}

/** How inlines are drawn: see `renderMarkdown`. */
interface Drawing {
  breaks: boolean;
  files?: FileLinks;
}

/**
 * The previous render, by container, to reuse its DOM: its blocks, as JSON,
 * and how its links to files open.
 */
const rendered = new WeakMap<
  Element,
  { blocks: string[]; files?: FileLinks }
>();

/**
 * Renders `blocks` into `container`, keeping the DOM of each block that is
 * the same as last time, so that a streamed reply redraws only its tail and
 * a selection in it survives. While `streaming`, the last block's code
 * stays plain, to be coloured once, when the block is done, but its
 * formulas, each closed, are drawn at once. With `breaks`, as in a chat, a
 * line break in a paragraph's source is drawn as one; without, as in a
 * file, it is a space, as CommonMark has it. Without `wraps`, no code
 * block offers to wrap its lines. Without `files`, a link to a file on the
 * chat's computer is its text.
 */
export function renderMarkdown(
  container: HTMLElement,
  blocks: readonly MdBlock[],
  streaming = false,
  breaks = false,
  wraps?: CodeWraps,
  files?: FileLinks,
): void {
  const last = rendered.get(container);
  // Links that open elsewhere are drawn anew.
  const before = last && last.files === files ? last.blocks : [];
  const after = blocks.map((block) => JSON.stringify(block));
  // Marked, so that the block renders again once it is done.
  if (streaming && after.length) after[after.length - 1] += " (streaming)";
  const doc = container.ownerDocument;
  for (let i = 0; i < after.length; i++) {
    if (before[i] === after[i] && container.children[i]) continue;
    const node = renderBlock(doc, blocks[i], 0, { breaks, files });
    if (!streaming || i < after.length - 1) colourCode(node);
    drawMath(node);
    wraps?.add(node, i);
    const old = container.children[i];
    if (old) {
      wraps?.remove(old);
      old.replaceWith(node);
    } else {
      container.append(node);
    }
  }
  while (container.children.length > after.length) {
    const dropped = container.lastElementChild!;
    wraps?.remove(dropped);
    dropped.remove();
  }
  rendered.set(container, { blocks: after, files });
}

/** The message each container last drew, as JSON, to keep its DOM. */
const drawnMessages = new WeakMap<Element, string>();

/**
 * Renders `blocks`, a person's message as the core shows it, into
 * `container`, in place of what it held: its quotes, lists and emphasis
 * styled, and the rest as typed, in text nodes that keep its line breaks. The
 * same `blocks` as last time keep their DOM, so that a selection in it
 * survives.
 */
export function renderMessage(
  container: Element,
  blocks: readonly MdBlock[],
): void {
  const json = JSON.stringify(blocks);
  if (drawnMessages.get(container) === json) return;
  drawnMessages.set(container, json);
  const doc = container.ownerDocument;
  const drawn = blocks.map((b) => renderBlock(doc, b, 0, { breaks: true }));
  container.replaceChildren(...drawn);

  // A blank line at a paragraph's end has no height of its own. It needs
  // one but at the message's end, which shows nothing after it.
  for (const p of container.querySelectorAll("p")) {
    const blank = /(^|[\r\n])$/.test(p.textContent ?? "");
    if (blank && p !== container.lastElementChild) {
      p.append(doc.createElement("br"));
    }
  }
}

/** The most quotes and lists, or spans, rendered inside one another. */
const MAX_DEPTH = 10;

function renderBlock(
  doc: Document,
  block: MdBlock,
  depth: number,
  how: Drawing,
): Element {
  switch (block.kind) {
    case "paragraph":
      return withInlines(doc, doc.createElement("p"), block.inlines, 0, how);
    case "heading":
      return heading(doc, block.level, block.inlines, how);
    case "quote":
      return withBlocks(
        doc,
        doc.createElement("blockquote"),
        block.blocks,
        depth,
        how,
      );
    case "list":
      return list(doc, block.start, block.items, depth, how);
    case "code":
      return codeBlock(doc, block.lang, block.text);
    case "table":
      return table(doc, block.align, block.head, block.rows, how);
    case "rule":
      return doc.createElement("hr");
    case "footnotes":
      return footnotes(doc, block.notes, depth, how);
    default:
      // A kind this UI doesn't know renders as nothing.
      return doc.createElement("div");
  }
}

/** The notes, at the end, set off by a rule and in smaller text. */
function footnotes(
  doc: Document,
  notes: MdBlock[][],
  depth: number,
  how: Drawing,
): Element {
  const element = doc.createElement("ol");
  element.className = "footnotes";
  element.setAttribute("aria-label", "Footnotes");
  if (!Array.isArray(notes) || depth >= MAX_DEPTH) return element;
  fitMarkers(element, String(notes.length).length);
  for (const note of notes) {
    // Focusable, as its reference's target.
    const li = doc.createElement("li");
    li.tabIndex = -1;
    element.append(withBlocks(doc, li, note, depth, how));
  }
  return element;
}

/**
 * A footnote's raised number: a link to its note's link if the note is only
 * a link, else to the note, which it scrolls to and focuses.
 */
function footnoteRef(
  doc: Document,
  number: number,
  url: string | null,
  linked: boolean,
): Element {
  const sup = doc.createElement("sup");
  sup.className = "footnote-ref";
  const shown = Number.isSafeInteger(number) ? String(number) : "?";
  if (linked) {
    sup.textContent = shown;
    return sup;
  }
  const link = doc.createElement("a");
  link.textContent = shown;
  link.setAttribute("aria-label", `Footnote ${shown}`);
  const href = safeUrl(url);
  if (href) {
    link.href = href;
    link.target = "_blank";
    link.rel = "noopener noreferrer nofollow";
  } else {
    link.href = `#footnote-${shown}`;
    link.addEventListener("click", (event) => {
      const note = noteOf(link, number);
      if (!note) return;
      event.preventDefault();
      note.scrollIntoView({ block: "nearest" });
      note.focus({ preventScroll: true });
    });
  }
  sup.append(link);
  return sup;
}

/**
 * The note numbered `number` in the footnotes of the nearest ancestor of
 * `from` that holds some.
 */
function noteOf(from: Element, number: number): HTMLElement | null {
  for (let at = from.parentElement; at; at = at.parentElement) {
    const notes = [...at.children].find((child) =>
      child.classList.contains("footnotes"),
    );
    if (notes) return (notes.children[number - 1] as HTMLElement) ?? null;
  }
  return null;
}

function withBlocks(
  doc: Document,
  parent: Element,
  blocks: readonly MdBlock[],
  depth: number,
  how: Drawing,
): Element {
  if (depth >= MAX_DEPTH || !Array.isArray(blocks)) return parent;
  for (const block of blocks) {
    parent.append(renderBlock(doc, block, depth + 1, how));
  }
  return parent;
}

/**
 * A heading two levels down, below the page's and the chat's own; its class
 * keeps the size its level asks for.
 */
function heading(
  doc: Document,
  level: number,
  inlines: Inline[],
  how: Drawing,
): Element {
  const clamped = Number.isInteger(level) ? Math.min(Math.max(level, 1), 6) : 1;
  const tag = HEADING_TAGS[Math.min(clamped + 2, 6) - 1];
  const element = doc.createElement(tag);
  element.className = `h${clamped}`;
  return withInlines(doc, element, inlines, 0, how);
}

const HEADING_TAGS = ["h1", "h2", "h3", "h4", "h5", "h6"] as const;

function list(
  doc: Document,
  start: number | null,
  items: ListItem[],
  depth: number,
  how: Drawing,
): Element {
  const ordered = typeof start === "number" && Number.isSafeInteger(start);
  const element = doc.createElement(ordered ? "ol" : "ul");
  if (ordered && start !== 1) (element as HTMLOListElement).start = start;
  if (!Array.isArray(items) || depth >= MAX_DEPTH) return element;
  const markers = items.map(({ marker }) => typedMarker(marker));
  if (ordered) {
    // Each less its `.` or `)`.
    const typed = markers.flatMap((marker) => marker?.length ?? []);
    const largest = Math.max(start, start + items.length - 1);
    const digits = typed.length
      ? Math.max(...typed) - 1
      : String(largest).length;
    fitMarkers(element, digits);
  }
  for (const [i, item] of items.entries()) {
    const li = doc.createElement("li");
    if (markers[i]) li.style.listStyleType = `"${markers[i]} "`;
    if (typeof item.checked === "boolean") {
      li.className = "task";
      const box = doc.createElement("input");
      box.type = "checkbox";
      box.checked = item.checked;
      box.disabled = true;
      li.append(box);
    }
    element.append(withBlocks(doc, li, item.blocks, depth, how));
  }
  return element;
}

/** An item's `marker`, as a person typed it, if it is one, such as `3)`. */
function typedMarker(marker: unknown): string | null {
  return typeof marker === "string" && /^\d{1,9}[.)]$/.test(marker)
    ? marker
    : null;
}

/**
 * Sets `--digits` on ordered list `element` to the number of `digits` in its
 * longest number, which the stylesheet makes room for in its padding.
 */
function fitMarkers(element: HTMLElement, digits: number) {
  element.style.setProperty("--digits", String(digits));
}

/** The most of a code block's text that is coloured; more stays plain. */
export const MAX_COLOURED = 50_000;

/** Each code block's code to colour: its language and text. */
const toColour = new WeakMap<Element, { lang: string; text: string }>();

/**
 * A chunk that `load` loads on first use. Each `use` runs with it once it
 * has loaded. If the load fails, no `use` runs, and the next tries again.
 */
function lazy<T>(name: string, load: () => Promise<T>) {
  let chunk: T | undefined;
  let loading: Promise<void> | undefined;
  return (use: (chunk: T) => void) => {
    if (chunk) return use(chunk);
    loading ??= load().then(
      (loaded) => {
        chunk = loaded;
      },
      (e) => {
        loading = undefined;
        console.error(`${name} didn't load`, e);
      },
    );
    loading.then(() => chunk && use(chunk));
  };
}

const withHighlighter = lazy("The highlighter", () => import("./highlight"));

/** Colours each code block's code in `node` once the highlighter loads. */
function colourCode(node: Element): void {
  const codes = [...node.querySelectorAll("code")].filter((code) =>
    toColour.has(code),
  );
  if (!codes.length) return;
  withHighlighter((highlighter) => {
    for (const code of codes) {
      const { lang, text } = toColour.get(code)!;
      highlighter.highlight(code, lang, text);
    }
  });
}

/** Each formula's span: its TeX, and whether it is display math. */
const formulas = new WeakMap<Element, { tex: string; display: boolean }>();

const withMath = lazy("KaTeX", () => import("./math"));

/** Draws each formula in `node` once KaTeX loads. */
function drawMath(node: Element): void {
  const spans = [...node.querySelectorAll(".math")].filter((span) =>
    formulas.has(span),
  );
  if (!spans.length) return;
  watchCopies(node.ownerDocument);
  withMath((math) => {
    for (const span of spans) {
      const { tex, display } = formulas.get(span)!;
      if (math.draw(span, tex, display)) span.classList.add("drawn");
    }
  });
}

/**
 * Code in a box, with its language, and Wrap and Copy buttons, above it. Wrap
 * shows once `CodeWraps` sets it up.
 */
function codeBlock(doc: Document, lang: string | null, text: string): Element {
  const box = doc.createElement("div");
  box.className = "code-block";
  const bar = doc.createElement("div");
  bar.className = "code-bar";
  const label = doc.createElement("span");
  label.textContent = typeof lang === "string" && lang ? lang : "text";
  const wrap = doc.createElement("button");
  wrap.type = "button";
  wrap.className = "ghost icon sm wrap";
  wrap.title = WRAP_LABEL;
  wrap.setAttribute("aria-label", WRAP_LABEL);
  wrap.setAttribute("aria-pressed", "false");
  wrap.hidden = true;
  wrap.append(iconElement(doc, "wrap-text"));
  const copy = doc.createElement("button");
  copy.type = "button";
  copy.className = "ghost sm copy";
  copy.textContent = "Copy";
  copy.setAttribute("aria-label", "Copy code");
  copy.addEventListener("click", () => copyCode(copy, String(text)));
  bar.append(label, wrap, copy);

  // Focusable, so that the keyboard can scroll its long lines.
  const pre = doc.createElement("pre");
  pre.className = "sideways";
  pre.tabIndex = 0;
  const code = doc.createElement("code");
  code.textContent = String(text);
  if (
    typeof lang === "string" &&
    lang &&
    code.textContent.length <= MAX_COLOURED
  ) {
    toColour.set(code, { lang, text: code.textContent });
  }
  wrapButtons.set(code, wrap);
  pre.append(code);
  box.append(bar, pre);
  return box;
}

// --- Wrapping a code block's lines --- //

/** The name of a Wrap button, a code block's or a tool call's. */
export const WRAP_LABEL = "Wrap long lines";

/** Each code block's code: the block's Wrap button. */
const wrapButtons = new WeakMap<Element, HTMLButtonElement>();

/**
 * Which code blocks wrap their lines, by each one's place in the markdown,
 * the same each time it is drawn: `2.0` for the first in the third block.
 */
export interface Wrapped {
  get(place: string): boolean | undefined;
  set(place: string, on: boolean): void;
}

/**
 * The Wrap buttons of a markdown's code blocks. A press wraps its block's
 * long lines, or lets them scroll again, which `wrapped` keeps, so that the
 * block wraps as it did when it is drawn again, as it streams, or anew. A
 * button shows only while a line is too long for its block, or they wrap.
 */
export class CodeWraps {
  /** Sees each block's code change size: see `tooWide`. */
  readonly #observer = new ResizeObserver((entries) => {
    for (const { target } of entries) fitWrap(target);
  });

  constructor(private readonly wrapped: Wrapped = new Map()) {}

  /** Sets up the buttons in `node`, newly drawn as the markdown's block `i`. */
  add(node: Element, i: number): void {
    codesIn(node).forEach((code, n) => {
      const place = `${i}.${n}`;
      setWrap(code, this.wrapped.get(place) ?? false);
      wrapButtons.get(code)?.addEventListener("click", () => {
        const on = !code.parentElement?.classList.contains("wrap");
        setWrap(code, on);
        this.wrapped.set(place, on);
        fitWrap(code);
      });
      this.#observer.observe(code);
    });
  }

  /** Stops watching the code in `node`, which the markdown drops. */
  remove(node: Element): void {
    for (const code of codesIn(node)) this.#observer.unobserve(code);
  }

  /** Stops watching all, for a markdown no longer shown. */
  stop(): void {
    this.#observer.disconnect();
  }
}

/** The code of each code block in `node`, in order. */
function codesIn(node: Element): Element[] {
  return [...node.querySelectorAll("code")].filter((code) =>
    wrapButtons.has(code),
  );
}

/**
 * Wraps the long lines of `code`'s block, or lets them scroll, as `on`
 * says. While they wrap, its button shows; else `fitWrap` shows it.
 */
function setWrap(code: Element, on: boolean): void {
  code.parentElement?.classList.toggle("wrap", on);
  const button = wrapButtons.get(code);
  if (!button) return;
  button.setAttribute("aria-pressed", String(on));
  button.hidden = !on;
}

/**
 * Shows the Wrap button of `code`'s block while a line is too long for the
 * block, or while they wrap: as wrapped, none is.
 */
function fitWrap(code: Element): void {
  const button = wrapButtons.get(code);
  if (!button) return;
  const wraps = code.parentElement?.classList.contains("wrap");
  button.hidden = !wraps && !tooWide(code);
}

/**
 * Whether a line of `code` is too long for the `pre` it is in. The code is
 * as wide as its longest line, or as the `pre` if that is wider, so that an
 * observer of its size sees a line become, or stop being, too long: as the
 * `pre` changes size, as text comes, and as a font loads.
 */
export function tooWide(code: Element): boolean {
  const pre = code.parentElement;
  return !!pre && pre.scrollWidth > pre.clientWidth;
}

async function copyCode(button: HTMLButtonElement, text: string) {
  let copied = false;
  try {
    await navigator.clipboard.writeText(text);
    copied = true;
  } catch {
    // The browser refused; say so.
  }
  button.textContent = copied ? "Copied" : "Copy failed";
  setTimeout(() => (button.textContent = "Copy"), 2000);
}

const ALIGN_CLASSES: Partial<Record<Align, string>> = {
  left: "align-left",
  center: "align-center",
  right: "align-right",
};

function table(
  doc: Document,
  align: Align[],
  head: Inline[][],
  rows: Inline[][][],
  how: Drawing,
): Element {
  // Wide tables scroll inside their own box.
  const scroll = doc.createElement("div");
  scroll.className = "table-scroll sideways";
  scroll.tabIndex = 0;
  const element = doc.createElement("table");
  const row = (cells: Inline[][], tag: "th" | "td") => {
    const tr = doc.createElement("tr");
    (Array.isArray(cells) ? cells : []).forEach((cell, i) => {
      const td = doc.createElement(tag);
      const aligned = Array.isArray(align) ? ALIGN_CLASSES[align[i]] : null;
      if (aligned) td.className = aligned;
      // A cell is one line, with no break in it.
      tr.append(withInlines(doc, td, cell, 0, { ...how, breaks: false }));
    });
    return tr;
  };
  const thead = doc.createElement("thead");
  thead.append(row(head, "th"));
  const tbody = doc.createElement("tbody");
  for (const cells of Array.isArray(rows) ? rows : []) {
    tbody.append(row(cells, "td"));
  }
  element.append(thead, tbody);
  scroll.append(element);
  return scroll;
}

/**
 * `parent` with `inlines` in it, drawn as `how` says; `linked` if it is in a
 * link already.
 */
function withInlines(
  doc: Document,
  parent: Element,
  inlines: readonly Inline[],
  depth: number,
  how: Drawing,
  linked = false,
): Element {
  if (!Array.isArray(inlines)) return parent;
  for (const [i, inline] of inlines.entries()) {
    const node = renderInline(doc, inline, depth, how, linked);
    if (!node) continue;
    // A comma between adjacent references, so that 1 and 3 don't read 13.
    if (
      inline.kind === "footnote_ref" &&
      inlines[i - 1]?.kind === "footnote_ref"
    ) {
      (node as Element).prepend(",");
    }
    parent.append(node);
  }
  return parent;
}

function renderInline(
  doc: Document,
  inline: Inline,
  depth: number,
  how: Drawing,
  linked: boolean,
): Node | null {
  const nested = (tag: string, inlines: Inline[]) =>
    depth >= MAX_DEPTH
      ? doc.createTextNode(inlinesText(inlines))
      : withInlines(
          doc,
          doc.createElement(tag),
          inlines,
          depth + 1,
          how,
          linked,
        );
  switch (inline.kind) {
    case "text":
      return doc.createTextNode(String(inline.text));
    case "code": {
      const code = doc.createElement("code");
      code.textContent = String(inline.text);
      return code;
    }
    case "math": {
      const display = inline.display === true;
      const tex = String(inline.text);
      const math = doc.createElement("span");
      if (display) {
        // Focusable, so that the keyboard can scroll a wide one. Its source
        // is the box's one child until it is drawn: see `.sideways`.
        math.className = "math display sideways";
        math.tabIndex = 0;
        const source = doc.createElement("span");
        source.textContent = tex;
        math.append(source);
      } else {
        math.className = "math";
        math.textContent = tex;
      }
      formulas.set(math, { tex, display });
      return math;
    }
    case "emphasis":
      return nested("em", inline.inlines);
    case "strong":
      return nested("strong", inline.inlines);
    case "strikethrough":
      return nested("del", inline.inlines);
    case "link": {
      // A link in a link, as an image in one becomes, is its text.
      const url = safeUrl(inline.url);
      if (!url || linked || depth >= MAX_DEPTH) {
        return nested("span", inline.inlines);
      }
      const link = doc.createElement("a");
      link.href = url;
      link.target = "_blank";
      link.rel = "noopener noreferrer nofollow";
      return withInlines(doc, link, inline.inlines, depth + 1, how, true);
    }
    case "file": {
      const { path, inlines } = inline;
      if (!how.files || linked || depth >= MAX_DEPTH) {
        return nested("span", inlines);
      }
      const label: Inline[] = inlines?.length
        ? inlines
        : [{ kind: "text", text: path }];
      const link = fileLink(doc, String(path), inline.folder, how.files);
      return withInlines(doc, link, label, depth + 1, how, true);
    }
    case "soft_break":
      return how.breaks ? doc.createElement("br") : doc.createTextNode(" ");
    case "hard_break":
      return doc.createElement("br");
    case "footnote_ref":
      return footnoteRef(doc, inline.number, inline.url, linked);
    default:
      return null;
  }
}

/**
 * A link that opens the file, or the `folder`, at `path` as `files` does,
 * with an icon of a folder, a page or another file, for its label to go in.
 * The path only ever goes through `files`, and is no address of its own.
 */
function fileLink(
  doc: Document,
  path: string,
  folder: boolean,
  files: FileLinks,
): Element {
  const link = doc.createElement("a");
  const href = files.href(path, folder);
  link.href = href;
  link.addEventListener("click", (e) => files.follow(e, path, folder));
  const icon = doc.createElement("span");
  icon.className = "file-icon";
  const kind = folder ? "folder" : files.page(path) ? "page" : "file";
  icon.append(iconElement(doc, kind, 14));
  link.append(icon);
  return link;
}

// --- As text --- //

/** `blocks` as plain text, roughly as markdown: for copying and reading out. */
export function markdownText(blocks: readonly MdBlock[]): string {
  return blocks.map((block) => blockText(block, "")).join("\n\n");
}

function blockText(block: MdBlock, indent: string): string {
  switch (block.kind) {
    case "paragraph":
      return indent + inlinesMarkdown(block.inlines);
    case "heading": {
      const hashes = "#".repeat(block.level);
      return `${indent}${hashes} ${inlinesMarkdown(block.inlines)}`;
    }
    case "quote":
      return block.blocks.map((b) => blockText(b, `${indent}> `)).join("\n");
    case "list":
      return block.items
        .map((item, i) => {
          const mark = block.start === null ? "-" : `${block.start + i}.`;
          const box =
            item.checked === null ? "" : item.checked ? "[x] " : "[ ] ";
          const [first, ...rest] = item.blocks.map((b) =>
            blockText(b, `${indent}  `),
          );
          const head = `${indent}${mark} ${box}${(first ?? "").trimStart()}`;
          return [head, ...rest].join("\n");
        })
        .join("\n");
    case "code": {
      const fence = `${indent}\`\`\``;
      const text = block.text.replace(/\n$/, "");
      return `${fence}${block.lang ?? ""}\n${text}\n${fence}`;
    }
    case "table": {
      const row = (cells: Inline[][]) =>
        `${indent}| ${cells.map(inlinesMarkdown).join(" | ")} |`;
      return [row(block.head), ...block.rows.map(row)].join("\n");
    }
    case "rule":
      return `${indent}---`;
    case "footnotes":
      return block.notes
        .map((note, i) => {
          const text = note.map((b) => blockText(b, "")).join(" ");
          return `${indent}[^${i + 1}]: ${text}`;
        })
        .join("\n");
    default:
      return "";
  }
}

/**
 * The text of `inlines` with their links, bare if a link's text is its URL,
 * and the footnotes' references, but no other formatting.
 */
function inlinesMarkdown(inlines: readonly Inline[]): string {
  if (!Array.isArray(inlines)) return "";
  return inlines
    .map((inline) => {
      switch (inline.kind) {
        case "emphasis":
        case "strong":
        case "strikethrough":
          return inlinesMarkdown(inline.inlines);
        case "link":
          return linkMarkdown(String(inline.url), inline.inlines);
        case "file":
          return fileMarkdown(
            String(inline.path),
            inline.folder === true,
            inline.inlines,
          );
        case "footnote_ref":
          return `[^${inline.number}]`;
        case "math":
          return mathMarkdown(String(inline.text), inline.display === true);
        case "soft_break":
          return "\n";
        default:
          return inlinesText([inline]);
      }
    })
    .join("");
}

/**
 * A formula as markdown: between `$`, or `$$` for display math. A `$` beside
 * a space neither opens nor closes math, so the TeX is trimmed.
 */
function mathMarkdown(tex: string, display: boolean): string {
  const mark = display ? "$$" : "$";
  return `${mark}${tex.trim()}${mark}`;
}

/** The documents whose copies `copyMath` handles. */
const watched = new WeakSet<Document>();

/** Has `copyMath` handle each copy in `doc`, once. */
function watchCopies(doc: Document): void {
  if (watched.has(doc)) return;
  watched.add(doc);
  doc.addEventListener("copy", (event) => copyMath(doc, event));
}

/**
 * Copies the selection in `doc`, if it holds a formula, with each formula
 * whole and as markdown, not as it is drawn: as text, and as HTML.
 */
function copyMath(doc: Document, event: ClipboardEvent): void {
  const selection = doc.getSelection();
  if (!selection?.rangeCount || selection.isCollapsed) return;
  if (!event.clipboardData) return;
  const range = selection.getRangeAt(0).cloneRange();
  const start = mathOf(range.startContainer);
  if (start) range.setStartBefore(start);
  const end = mathOf(range.endContainer);
  if (end) range.setEndAfter(end);
  const spans = [...doc.querySelectorAll(".math")].filter((span) =>
    range.intersectsNode(span),
  );
  if (!spans.some((span) => formulas.has(span))) return;

  // The range holds each span whole, so the clones are in the spans' order.
  const copy = doc.createElement("div");
  copy.append(range.cloneContents());
  copy.querySelectorAll(".math").forEach((clone, i) => {
    const formula = formulas.get(spans[i]);
    if (formula)
      clone.replaceChildren(mathMarkdown(formula.tex, formula.display));
  });
  // Laid out, but out of sight, for its text to have its line breaks.
  copy.style.cssText = "position: fixed; left: -100vw; top: 0";
  doc.body.append(copy);
  // biome-ignore lint/performance/useDomNodeTextContent: for line breaks.
  event.clipboardData.setData("text/plain", copy.innerText);
  event.clipboardData.setData("text/html", copy.innerHTML);
  copy.remove();
  event.preventDefault();
}

/** The formula's span that holds `node`, if any. */
function mathOf(node: Node): Element | null | undefined {
  const element =
    node.nodeType === Node.ELEMENT_NODE
      ? (node as Element)
      : node.parentElement;
  return element?.closest(".math");
}

/**
 * A URL that the core links when bare in text, and takes whole: `http` or
 * `https`, a host, no `<`, and no punctuation at its end.
 */
const BARE_URL = /^https?:\/\/[\p{L}\p{N}][^<]*(?<![?!.,:*_~])$/u;

/**
 * A link as markdown that parses back to it: bare if its text is its URL and
 * the core links that bare, else as `linkTo` writes it.
 */
function linkMarkdown(url: string, inlines: readonly Inline[]): string {
  const text = inlinesMarkdown(inlines);
  const bare = standsBare(url) && BARE_URL.test(url);
  return bare && (!text || text === url) ? url : linkTo(url, text);
}

/**
 * A link to a file as markdown that parses back to it: to its path, which
 * says where the file is once the text is outside the app. A folder's ends
 * in the `/` that says it is one, and a `%` that would begin an escape is
 * escaped, as the core decodes a path's.
 */
function fileMarkdown(
  path: string,
  folder: boolean,
  inlines: readonly Inline[],
): string {
  const whole = folder && path !== "~" && path !== "/" ? `${path}/` : path;
  const dest = whole.replace(/%(?=[0-9a-f]{2})/gi, "%25");
  return linkTo(dest, inlinesMarkdown(inlines));
}

/**
 * `[text](dest)`, with `\`, `[` and `]` escaped in the text. A destination
 * that can't stand bare there is in `<>`, with its `\`, `<` and `>` escaped
 * and a line break percent-encoded, as neither form holds one.
 */
function linkTo(dest: string, text: string): string {
  const angled = dest
    .replace(/[\\<>]/g, "\\$&")
    .replace(/[\r\n]/g, encodeURIComponent);
  const shown = standsBare(dest) ? dest : `<${angled}>`;
  return `[${text.replace(/[\\[\]]/g, "\\$&")}](${shown})`;
}

/**
 * Whether `url` can stand bare as a link's destination: it has no space,
 * control character or `\`, doesn't begin with `<`, and its parentheses pair.
 */
function standsBare(url: string): boolean {
  if (!url || url.startsWith("<") || /[\s\p{Cc}\\]/u.test(url)) return false;
  let depth = 0;
  for (const c of url) {
    if (c === "(") depth++;
    else if (c === ")" && --depth < 0) return false;
  }
  return depth === 0;
}

/** The text of `inlines`, without their formatting. */
function inlinesText(inlines: readonly Inline[]): string {
  if (!Array.isArray(inlines)) return "";
  return inlines
    .map((inline) => {
      switch (inline.kind) {
        case "text":
        case "code":
        case "math":
          return String(inline.text);
        case "emphasis":
        case "strong":
        case "strikethrough":
        case "link":
        case "file":
          return inlinesText(inline.inlines);
        case "soft_break":
          return " ";
        case "hard_break":
          return "\n";
        default:
          return "";
      }
    })
    .join("");
}
