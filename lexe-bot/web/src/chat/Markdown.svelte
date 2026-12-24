<script lang="ts">
import { onDestroy, untrack } from "svelte";
import type { MdBlock } from "../../wasm/lexe_bot_wasm.js";
import { expanded } from "./expanded.svelte";
import { CodeWraps, type FileLinks, renderMarkdown } from "./markdown";
import { Pacer } from "./pace";

/**
 * The core's parsed markdown, as DOM: see `./markdown`. Its last block's
 * code is coloured once it is no longer `streaming`. A chat sets `breaks`,
 * to draw a line break in a paragraph's source as one, which a file shows
 * as a space.
 */
let {
  blocks,
  streaming = false,
  breaks = false,
  files,
  key,
}: {
  blocks: readonly MdBlock[];
  streaming?: boolean;
  breaks?: boolean;
  /** How its links to files open; without it, they are their text. */
  files?: FileLinks;
  /**
   * The key of the chat block it draws, under which its code blocks keep
   * whether they wrap as the block scrolls out of the list and back. Without
   * one, they keep it only while shown.
   */
  key?: string;
} = $props();

/** Whether each code block wraps, by its place, without a `key`. */
const shown = new Map<string, boolean>();
/**
 * Its code blocks' Wrap buttons. With a `key`, whether each wraps lives in
 * `expanded`, read untracked, so that a press redraws nothing.
 */
const wraps = new CodeWraps({
  get: (place) =>
    key === undefined
      ? shown.get(place)
      : untrack(() => expanded.get(`${key}-wrap-${place}`)),
  set: (place, on) => {
    if (key === undefined) shown.set(place, on);
    else expanded.set(`${key}-wrap-${place}`, on);
  },
});

/** Draws the markdown, paced while it streams: see `./pace`. */
const pacer = new Pacer<Parameters<typeof renderMarkdown>>((args) =>
  renderMarkdown(...args),
);
onDestroy(() => {
  pacer.stop();
  wraps.stop();
});
</script>

<div
  class="md"
  {@attach (element) => {
    pacer.update([element, blocks, streaming, breaks, wraps, files], streaming);
  }}
></div>

<style>
  /* Clips what a formula's spacing moves past the message. */
  .md {
    color: var(--text-strong);
    line-height: var(--lh-body);
    overflow-wrap: anywhere;
    contain: paint;
  }

  .md > :global(*) {
    margin: 0;
  }

  .md > :global(* + *) {
    margin-top: var(--space-4);
  }

  .md :global(:is(.h1, .h2, .h3, .h4, .h5, .h6)) {
    margin-top: var(--space-6);
    color: var(--text-strong);
    font-weight: var(--fw-strong);
    line-height: 1.3;
  }

  .md > :global(:is(.h1, .h2, .h3, .h4, .h5, .h6):first-child) {
    margin-top: 0;
  }

  .md :global(.h1) {
    font-size: var(--fs-xl);
  }

  .md :global(.h2) {
    font-size: var(--fs-lg);
  }

  .md :global(:is(.h3, .h4, .h5, .h6)) {
    font-size: var(--fs-base);
  }

  /* Its own markers, not those of the virtual list's `ul` around it. */
  .md :global(:is(ul, ol)) {
    padding-left: var(--space-6);
    list-style-type: disc;
  }

  /* A marker hangs in its list's padding, and `.md` clips what passes its
   * edge. So the padding grows by a digit for each of the largest number's
   * `--digits`, set by `markdown.ts`, past the first. A marker's digits are
   * tabular, a little over 1ch each. */
  .md :global(ol) {
    padding-left: calc(var(--space-6) + (var(--digits, 1) - 1) * 1.05ch);
    list-style-type: decimal;
  }

  .md :global(:is(ul, ol) ul) {
    list-style-type: circle;
  }

  .md :global(li + li),
  .md :global(li > * + *) {
    margin-top: var(--space-1);
  }

  .md :global(li > p) {
    margin: 0;
  }

  .md :global(li.task) {
    display: flex;
    gap: var(--space-2);
    align-items: baseline;
    margin-left: calc(-1 * var(--space-5));
    list-style: none;
  }

  .md :global(li.task > input) {
    flex: none;
    transform: translateY(0.15em);
  }

  .md :global(blockquote) {
    padding-left: var(--space-4);
    border-left: 3px solid var(--border-strong);
    color: var(--text-2);
  }

  .md :global(blockquote > * + *) {
    margin-top: var(--space-3);
  }

  .md :global(hr) {
    border: 0;
    border-top: 1px solid var(--border);
  }

  .md :global(a) {
    color: var(--accent);
    text-decoration: underline;
    text-decoration-thickness: 1px;
  }

  /* A link to a file has an icon, a little apart from its label. A line may
   * break beside a picture in the text, so the icon is out of the flow, over
   * the padding of a word joiner, which stays with the label's first word,
   * and as generated text is not copied. */
  .md :global(.file-icon) {
    position: relative;
    padding-left: calc(14px + 0.2em);
  }

  .md :global(.file-icon::after) {
    content: "\2060";
  }

  .md :global(.file-icon svg) {
    position: absolute;
    top: 50%;
    left: 0;
    transform: translateY(-50%);
  }

  /* A footnote's number, raised and small, a little apart from the text. */
  .md :global(.footnote-ref) {
    margin-left: 0.05em;
    font-size: 0.7em;
    line-height: 0;
  }

  .md :global(.footnote-ref a) {
    padding: 0 0.1em;
    text-decoration: none;
  }

  .md :global(.footnote-ref a:hover) {
    text-decoration: underline;
  }

  /* The notes, set off quietly from the answer. */
  .md :global(ol.footnotes) {
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
    color: var(--text-2);
    font-size: var(--fs-sm);
    line-height: 1.5;
  }

  /* Where a reference's jump lands. */
  .md :global(ol.footnotes > li:focus) {
    border-radius: var(--radius-sm);
    outline: none;
    background: var(--surface-2);
  }

  .md :global(:not(pre) > code),
  .md :global(.math:not(.display, .drawn)),
  .md :global(.math.display:not(.drawn) > span) {
    padding: 0.1em 0.35em;
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    font-family: var(--font-mono);
    font-size: 0.85em;
  }

  /* On a shaded page, the fill that page sets. */
  .md :global(:not(pre) > code) {
    background: var(--md-fill, var(--surface-2));
  }

  /* On a line of its own, scrolling sideways if wider than the message: see
   * `.sideways`. Its colour is the one behind the message, `--md-bg`, or
   * else the page's, as a table's is. */
  .md :global(.math.display) {
    --sideways-bg: var(--md-bg, var(--bg));
    display: block;
    margin: var(--space-2) 0;
    overflow-y: hidden;
  }

  /* As written, on one line, centred. */
  .md :global(.math.display:not(.drawn)) {
    --sideways-bg: var(--surface-2);
    border-radius: var(--radius-sm);
  }

  .md :global(.math.display:not(.drawn) > span) {
    display: block;
    width: max-content;
    margin: 0 auto;
    white-space: nowrap;
  }

  /* While it scrolls, as some side is cut, its background is the box's, so
   * as not to fade with the text. */
  @supports (animation-timeline: scroll()) {
    .md :global(.math.display:not(.drawn)) {
      --scrolls: min(1, var(--cut-left) + var(--cut-right));
      background-color: color-mix(
        in srgb,
        var(--sideways-bg) calc(var(--scrolls) * 100%),
        transparent
      );
    }

    .md :global(.math.display:not(.drawn) > span) {
      background: color-mix(
        in srgb,
        var(--sideways-bg) calc((1 - var(--scrolls)) * 100%),
        transparent
      );
    }
  }

  /* Without the fade, its background is the box's, for the covers there, so
   * the box is as wide as the formula, or the message if narrower. */
  @supports not (animation-timeline: scroll()) {
    .md :global(.math.display:not(.drawn)) {
      width: fit-content;
      max-width: 100%;
      margin-inline: auto;
    }

    .md :global(.math.display:not(.drawn) > span) {
      background: none;
    }
  }

  /* KaTeX centres it. */
  .md :global(.math.display.drawn) {
    padding: 0.2em 0;
  }

  .md :global(.math.display:focus-visible) {
    outline-offset: -2px;
  }

  /* As wide as the formula, or the box if wider, to span all that scrolls. */
  .md :global(.math .katex-display) {
    width: max-content;
    min-width: 100%;
    margin: 0;
  }

  .md :global(.code-block) {
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--md-fill, var(--surface-2));
  }

  .md :global(.code-bar) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 2.25rem;
    padding: 0 var(--space-1) 0 var(--space-4);
    border-bottom: 1px solid var(--border);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }

  .md :global(.code-bar button) {
    height: 1.75rem;
    color: var(--text-muted);
  }

  .md :global(.code-bar button:hover) {
    color: var(--text-strong);
  }

  /* An icon, beside Copy, at the bar's end. */
  .md :global(.code-bar .wrap) {
    width: 1.75rem;
    margin-left: auto;
  }

  .md :global(.code-bar .wrap[aria-pressed="true"]) {
    background: var(--surface-3);
    color: var(--text-strong);
  }

  .md :global(.code-bar .wrap[hidden]) {
    display: none;
  }

  /* Scrolls sideways: see `.sideways`. */
  .md :global(pre) {
    --sideways-bg: var(--surface-2);
    margin: 0;
    padding: var(--space-3) 0;
    font-size: 0.8125rem;
    line-height: 1.6;
    tab-size: 4;
  }

  /* As wide as its longest line, or the box if wider, for `tooWide` in
   * `./markdown` to see that change, and to span all that scrolls. */
  .md :global(pre > code) {
    display: block;
    width: max-content;
    min-width: 100%;
    padding: 0 var(--space-4);
  }

  /* Its words break anywhere, as all of `.md`'s do. */
  .md :global(pre.wrap) {
    white-space: pre-wrap;
  }

  .md :global(pre.wrap > code) {
    width: auto;
  }

  .md :global(pre:focus-visible) {
    outline-offset: -2px;
  }

  /* Code's tokens, as `./highlight` classes them. */
  .md :global(.tok-keyword) {
    color: var(--code-keyword);
  }

  .md :global(.tok-string) {
    color: var(--ok-text);
  }

  .md :global(.tok-number) {
    color: var(--warn-text);
  }

  .md :global(.tok-title) {
    color: var(--accent);
  }

  .md :global(.tok-name) {
    color: var(--bad);
  }

  .md :global(.tok-comment) {
    color: var(--text-muted);
    font-style: italic;
  }

  .md :global(.tok-meta) {
    color: var(--text-2);
  }

  /* Wide tables scroll sideways: see `.sideways`. */
  .md :global(.table-scroll) {
    --sideways-bg: var(--md-bg, var(--bg));
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .md :global(table) {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--fs-sm);
  }

  .md :global(:is(th, td)) {
    padding: var(--space-2) var(--space-3);
    border-bottom: 1px solid var(--border);
    text-align: left;
    vertical-align: top;
  }

  .md :global(th) {
    background: var(--surface-2);
    font-weight: var(--fw-strong);
  }

  .md :global(tbody tr:last-child > *) {
    border-bottom: 0;
  }

  .md :global(.align-center) {
    text-align: center;
  }

  .md :global(.align-right) {
    text-align: right;
  }
</style>
