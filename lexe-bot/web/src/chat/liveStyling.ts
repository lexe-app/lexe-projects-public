/**
 * Bold and italics drawn as they are typed, in a CodeMirror editor of
 * CommonMark: `**bold**` or `__bold__` bold, and `*italic*` or `_italic_`
 * italic, as the parse tree finds them. Their marks are hidden but in a span
 * that the cursor or the selection touches, where they show, faint. Only
 * how the text is drawn changes, never the text.
 */

import { syntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  EditorState,
  type Range,
  StateEffect,
  StateField,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  type EditorView,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";

/** Each styled span of the parse tree, by its node's name. */
const SPANS: Record<string, Decoration> = {
  Emphasis: Decoration.mark({ tagName: "em" }),
  StrongEmphasis: Decoration.mark({ tagName: "strong" }),
};
/** A styled span's marks, while the cursor or the selection touches it. */
const SHOWN_MARK = Decoration.mark({ class: "cm-md-mark" });
/** A styled span's marks elsewhere. */
const HIDDEN_MARK = Decoration.replace({});

/** How an editor's styled spans are drawn: see `liveStyles`. */
export interface LiveStyles {
  decorations: DecorationSet;
  /**
   * Each hidden mark's outer edge, by its inner edge: where a click or a tap
   * that lands by the inner edge puts the cursor, outside the span, as it
   * shows there.
   */
  outward: Map<number, number>;
}

/**
 * How `state`'s styled spans between `from` and `to` are drawn, their marks
 * shown in those that the selection touches while the editor is `focused`.
 */
export function liveStyles(
  state: EditorState,
  focused: boolean,
  { from, to } = { from: 0, to: state.doc.length },
): LiveStyles {
  const styles: Range<Decoration>[] = [];
  const outward = new Map<number, number>();
  syntaxTree(state).iterate({
    from,
    to,
    enter: (node) => {
      const span = SPANS[node.name];
      if (!span) return;
      styles.push(span.range(node.from, node.to));

      // Its marks, as `EmphasisMark` children, one at each end.
      const touched = focused && touches(state, node.node);
      for (let mark = node.node.firstChild; mark; mark = mark.nextSibling) {
        if (mark.name !== "EmphasisMark") continue;
        styles.push(
          (touched ? SHOWN_MARK : HIDDEN_MARK).range(mark.from, mark.to),
        );
        if (touched) continue;
        if (mark.from === node.from) outward.set(mark.to, mark.from);
        else outward.set(mark.from, mark.to);
      }
    },
  });
  return { decorations: Decoration.set(styles, true), outward };
}

/**
 * Whether `state`'s selection touches styled span `span`, or one it is in,
 * so that `***both***` shows all its marks at once.
 */
function touches(state: EditorState, span: SyntaxNode | null): boolean {
  for (; span && SPANS[span.name]; span = span.parent) {
    const { from, to } = span;
    const ranges = state.selection.ranges;
    if (ranges.some((range) => range.from <= to && range.to >= from)) {
      return true;
    }
  }
  return false;
}

/** The styles that each state of an editor is drawn with. */
const drawn = new WeakMap<EditorState, LiveStyles>();

/** Ends a hold of an editor's styles: see `drawStyles`. */
const released = StateEffect.define<null>();

/** Begins (true) or ends (false) a touch: see `touching`. */
const touched = StateEffect.define<boolean>();

/**
 * Whether the editor was touched, with no key or edit since. The selection
 * that a tap sets is read from the page and labelled as a key's move would
 * be, so this tells the two apart.
 */
const touching = StateField.define<boolean>({
  create: () => false,
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(touched)) return effect.value;
    }
    return tr.docChanged ? false : value;
  },
});

/**
 * How long an editor's styles stay as a press found them once it is up:
 * longer than most double-clicks take, so that a double-click's second click
 * lands on the text the first did.
 */
export const HOLD_MS = 400;

/**
 * Draws an editor's styled spans in its viewport: see `liveStyles`. From a
 * press of the mouse or a finger in the editor until `HOLD_MS` after it is
 * up, they stay as the press found them, so that no text moves under the
 * pointer as marks show or hide, and a click, a double-click, a tap or a drag
 * selects what it was aimed at. A key or an edit ends the hold at once.
 */
const drawStyles = ViewPlugin.fromClass(
  class {
    styles: LiveStyles;
    held = false;
    /** The timer that ends the hold, once the press is up. */
    release: ReturnType<typeof setTimeout> | undefined;

    constructor(readonly view: EditorView) {
      this.styles = this.draw();
    }

    update(update: ViewUpdate) {
      if (update.docChanged) this.unhold();
      const release = update.transactions.some((tr) =>
        tr.effects.some((effect) => effect.is(released)),
      );
      const reparsed =
        syntaxTree(update.startState) !== syntaxTree(update.state);
      const changed =
        release ||
        update.docChanged ||
        update.selectionSet ||
        update.focusChanged ||
        update.viewportChanged ||
        reparsed;
      if (changed && !this.held) this.styles = this.draw();
      else drawn.set(update.state, this.styles);
    }

    destroy() {
      this.unhold();
    }

    /** Draws the styles of the editor's state, and keeps them by it. */
    draw(): LiveStyles {
      const { state, hasFocus, viewport } = this.view;
      const styles = liveStyles(state, hasFocus, viewport);
      drawn.set(state, styles);
      return styles;
    }

    /** Holds the styles from press `e` until `HOLD_MS` after it is up. */
    press(e: PointerEvent) {
      this.unhold();
      this.held = true;
      const doc = this.view.dom.ownerDocument;
      const ends = ["pointerup", "pointercancel"];
      const up = () => {
        for (const type of ends) doc.removeEventListener(type, up);
        if (!this.held) return;
        this.release = setTimeout(() => this.end(), HOLD_MS);
      };
      for (const type of ends) doc.addEventListener(type, up);

      const touch = e.pointerType === "touch";
      if (touch !== this.view.state.field(touching)) {
        this.view.dispatch({ effects: touched.of(touch) });
      }
    }

    /** Ends the hold without drawing, as an update about to draw does. */
    unhold() {
      clearTimeout(this.release);
      this.release = undefined;
      this.held = false;
    }

    /** Ends the hold, and draws the styles afresh. */
    end() {
      if (!this.held) return;
      this.unhold();
      this.view.dispatch({ effects: released.of(null) });
    }
  },
  {
    decorations: (plugin) => plugin.styles.decorations,
    eventObservers: {
      pointerdown(e) {
        if (e.button === 0) this.press(e);
      },
      keydown() {
        this.end();
        if (this.view.state.field(touching)) {
          this.view.dispatch({ effects: touched.of(false) });
        }
      },
    },
  },
);

/**
 * Puts a click's or a tap's cursor outside the hidden marks it lands inside,
 * as a click past the end of a line that ends in `**bold**` lands before the
 * closing marks, where typing would be bold.
 */
const clickOutward = EditorState.transactionFilter.of((tr) => {
  const outward = drawn.get(tr.startState)?.outward;
  const selection = tr.selection;
  if (!outward?.size || !selection) return tr;
  const pointer =
    tr.isUserEvent("select.pointer") ||
    (tr.isUserEvent("select") && tr.startState.field(touching));
  const { main } = selection;
  if (!pointer || selection.ranges.length > 1 || !main.empty) return tr;
  let at = main.head;
  for (let next = outward.get(at); next !== undefined; next = outward.get(at)) {
    at = next;
  }
  return at === main.head
    ? tr
    : [tr, { selection: EditorSelection.cursor(at), sequential: true }];
});

/** Bold and italics drawn as typed: see the module's docs. */
export const liveStyling = [touching, drawStyles, clickOutward];
