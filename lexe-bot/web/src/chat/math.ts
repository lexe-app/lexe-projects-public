/**
 * Math drawn by KaTeX from a formula's TeX alone. The TeX picks among the
 * elements, classes and styles KaTeX draws with, so it sets sizes and
 * spacing. `trust: false` makes KaTeX draw `\href`, `\url` and
 * `\includegraphics` as red text, and `strict` makes it refuse the `\html…`
 * commands. No option shuts off colour, so the colour commands are macros
 * that drop it. `maxSize` caps a length above zero, at `MAX_EM`, and none
 * below. So a drawing is still checked: one with a link, an image, an id,
 * data, a colour or a length of `MAX_EM` or more is refused, as is the red
 * text. A formula refused, longer than `MAX_TEX` or that defines a macro is
 * left as its source. The app draws by the same rules.
 *
 * This module is its own chunk, loaded once a formula shows, with KaTeX's
 * styles and fonts, which are files of this origin.
 */

import katex, { type KatexOptions } from "katex";
import "katex/dist/katex.min.css";
import { onAccountGone, onChatGone } from "../lib/views.svelte";

/** The longest TeX drawn, in UTF-16 code units. */
export const MAX_TEX = 4_000;

/** The length, either way and in ems, that a drawing's must stay under. */
const MAX_EM = 100;

/** The most drawings kept, for formulas drawn again as a reply streams. */
const KEPT = 500;

const OPTIONS: KatexOptions = {
  // MathML for screen readers, beside the HTML that shows.
  output: "htmlAndMathml",
  throwOnError: true,
  trust: false,
  // Ordinary formulas break LaTeX's other rules, as `≤` and display math's
  // `\\` do, and KaTeX draws them as meant; a `%` without a line after it
  // would hide the rest of its formula.
  strict: (code: string) =>
    code === "htmlExtension" || code === "commentAtEnd" ? "error" : "ignore",
  maxSize: MAX_EM,
  // KaTeX's default, pinned.
  maxExpand: 1_000,
};

/**
 * The colour commands, as macros that draw what they colour without it.
 * KaTeX expands a macro before a command of the same name, and its colour
 * names, as `\red`, are macros of `\textcolor`. It counts a macro's
 * arguments by the `#`s in it, so each names its colour, for
 * `\@secondoftwo` to drop.
 */
const UNCOLOURED = {
  "\\color": "\\@secondoftwo{#1}{}",
  "\\textcolor": "\\@secondoftwo{#1}{{#2}}",
  "\\colorbox": "\\@secondoftwo{#1}{\\text{#2}}",
  "\\fcolorbox": "\\@secondoftwo{#1#2}{\\text{#3}}",
};

/**
 * The commands that define a macro. KaTeX counts a macro's expansion once
 * towards `maxExpand`, however much it pastes, so a formula's own macros
 * could make it take minutes to draw. `\tag` defines `\df@tag` from the
 * formula's TeX, so KaTeX's own commands, whose names have an `@`, are
 * refused too.
 */
const DEFINERS = new Set([
  "def",
  "gdef",
  "edef",
  "xdef",
  "let",
  "futurelet",
  "newcommand",
  "renewcommand",
  "providecommand",
]);

/** Each formula's drawing, by its kind and TeX, or null if left as source. */
const drawings = new Map<string, Element | null>();
// They may be a deleted chat's, or a gone account's.
const forgetDrawings = () => drawings.clear();
onChatGone(forgetDrawings);
onAccountGone(forgetDrawings);

/**
 * Draws formula `tex` into `span` in place of its source, unless it is left
 * as its source. Whether it was drawn.
 */
export function draw(span: Element, tex: string, display: boolean): boolean {
  // The kind is a word of its own, so no TeX makes one kind's key another's.
  const key = `${display ? "display" : "inline"} ${tex}`;
  let drawing = drawings.get(key);
  if (drawing === undefined) {
    drawing = drawn(span.ownerDocument, tex, display);
    if (drawings.size >= KEPT) drawings.delete(drawings.keys().next().value!);
  }
  // Kept in the order last drawn, the oldest first.
  drawings.delete(key);
  drawings.set(key, drawing);
  if (!drawing) return false;
  span.replaceChildren(drawing.cloneNode(true));
  return true;
}

/** Formula `tex`, drawn, or null if it is left as its source. */
function drawn(doc: Document, tex: string, display: boolean): Element | null {
  if (tex.length > MAX_TEX || definesMacro(tex)) return null;
  const holder = doc.createElement("span");
  try {
    // KaTeX keeps global definitions, as `\tag`'s, in the macros it is given.
    const macros = { ...UNCOLOURED };
    katex.render(tex, holder, { ...OPTIONS, displayMode: display, macros });
  } catch {
    return null;
  }
  const drawing = holder.firstElementChild;
  return drawing && allowed(drawing) ? drawing : null;
}

/** Whether `tex` names a command of `DEFINERS`, or one of KaTeX's own. */
function definesMacro(tex: string): boolean {
  // Each command as KaTeX reads it: a backslash, then letters and `@`s, or
  // any one character.
  for (const [, name] of tex.matchAll(/\\([a-zA-Z@]+|.)/gs)) {
    if (DEFINERS.has(name) || name.includes("@")) return true;
  }
  return false;
}

/**
 * Whether `drawing` has no link, image, id, data, colour or length of
 * `MAX_EM` or more. Its MathML is never shown, and has the HTML's colours
 * and black for any `\rule`, so only the HTML's colours are checked.
 * `\phantom` draws in transparent, which is no colour.
 */
function allowed(drawing: Element): boolean {
  for (const element of [drawing, ...drawing.querySelectorAll("*")]) {
    if (element.localName === "a" || element.localName === "img") return false;
    for (const { name, value } of element.attributes) {
      if (/^(href|src|id|data-)/i.test(name)) return false;
      if (name !== "style") continue;
      if (/color\s*:(?!\s*transparent\s*(;|$))/i.test(value)) return false;
      // KaTeX writes a length of 1e21em or more with an exponent.
      for (const [, ems] of value.matchAll(/([\d.]+(?:e[+-]?\d+)?)em/g)) {
        if (Number(ems) >= MAX_EM) return false;
      }
    }
  }
  return true;
}
