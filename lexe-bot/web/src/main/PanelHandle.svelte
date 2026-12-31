<script lang="ts">
import {
  CHAT_MIN,
  type ChatTabs,
  focusTabsButton,
  hidePanel,
  PANEL_HIDES,
  PANEL_MIN,
  panelWidth,
} from "./tabs.svelte";

/**
 * The handle on the line between a chat and the panel beside it, which sets
 * the panel's width as it moves: by a drag, or by the arrow keys while it
 * has the focus. The chat keeps at least `CHAT_MIN`, the panel `PANEL_MIN`.
 * A drag let go where it would leave the panel under `PANEL_HIDES` hides
 * it, as its tabs button does, at the width it had before; until then, the
 * panel shows faded.
 */
let { tabs }: { tabs: ChatTabs } = $props();

/** How far a press of an arrow key moves the handle, in px. */
const STEP = 16;

let handle = $state<HTMLElement>();
/** The panel's width as laid out, and the room it shares with the chat. */
let laid = $state({ panel: 0, room: 0 });
/** The most the panel may have, the chat at its least. */
const max = $derived(Math.max(laid.room - CHAT_MIN, PANEL_MIN));
/**
 * The panel's width: as set, which the layout may not show yet, as far as
 * the room allows.
 */
const width = $derived(Math.min(panelWidth.current ?? laid.panel, max));
/**
 * The drag under way: where it began, the panel's width then and as the
 * pointer would have it now, and the width set before it.
 */
let drag = $state<{
  x: number;
  from: number;
  to: number;
  before: number | null;
} | null>(null);
/** Whether the drag, let go now, would hide the panel. */
const hides = $derived(!!drag && drag.to < PANEL_HIDES);

/** The chat beside the panel, as `Main` lays it out. */
const chatArea = () => document.getElementById("main");

function measure() {
  const panel = handle?.parentElement?.getBoundingClientRect().width ?? 0;
  const chat = chatArea()?.getBoundingClientRect().width ?? 0;
  laid = { panel, room: panel + chat };
}

// Again as the panel or the chat changes width, as a window's resize does.
$effect(() => {
  const panel = handle?.parentElement;
  const chat = chatArea();
  if (!panel) return;
  measure();
  const observer = new ResizeObserver(measure);
  observer.observe(panel);
  if (chat) observer.observe(chat);
  return () => observer.disconnect();
});

const clamp = (value: number, least: number, most: number) =>
  Math.round(Math.min(Math.max(value, least), most));

function onpointerdown(e: PointerEvent) {
  if (e.button !== 0 || !handle) return;
  // No text selected as it moves.
  e.preventDefault();
  handle.setPointerCapture(e.pointerId);
  measure();
  drag = { x: e.clientX, from: width, to: width, before: panelWidth.current };
}

function onpointermove(e: PointerEvent) {
  if (!drag) return;
  drag.to = clamp(drag.from + drag.x - e.clientX, 0, max);
  panelWidth.current = Math.max(drag.to, PANEL_MIN);
}

/** Ends the drag: under the limit, the panel hides at its width before. */
function end() {
  if (!drag) return;
  const { before } = drag;
  const hide = hides;
  drag = null;
  if (!hide) return;
  const focused = document.activeElement === handle;
  panelWidth.current = before;
  hidePanel(tabs);
  if (focused) focusTabsButton("chat");
}

/** Undoes the drag, as the browser took the pointer for itself. */
function cancel() {
  if (!drag) return;
  panelWidth.current = drag.before;
  drag = null;
}

/** Left widens the panel, Right narrows it, within its limits. */
function onkeydown(e: KeyboardEvent) {
  const step = { ArrowLeft: STEP, ArrowRight: -STEP }[e.key];
  if (!step) return;
  e.preventDefault();
  measure();
  panelWidth.current = clamp(width + step, PANEL_MIN, max);
}
</script>

<!-- A splitter: a focusable separator whose value is the panel's width,
which moves. An <hr> is a fixed one. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<!-- biome-ignore lint/a11y/useSemanticElements: as above. -->
<div
  bind:this={handle}
  class={["handle", drag && "dragging", hides && "hides"]}
  role="separator"
  aria-orientation="vertical"
  aria-label="Panel width"
  aria-valuenow={Math.round(width)}
  aria-valuemin={PANEL_MIN}
  aria-valuemax={Math.round(max)}
  tabindex="0"
  {onpointerdown}
  {onpointermove}
  onpointerup={end}
  onpointercancel={cancel}
  onlostpointercapture={end}
  {onkeydown}
></div>

<style>
  /* On the panel's border, half over the chat: wider than the line it
     draws, for the pointer's sake. */
  .handle {
    position: absolute;
    top: 0;
    bottom: 0;
    left: -4px;
    z-index: 5;
    width: 8px;
    cursor: col-resize;
    touch-action: none;
  }

  /* The line, which shows on hover, as it moves, and with the focus. */
  .handle::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 3px;
    width: 2px;
    background: transparent;
    transition: background-color var(--dur) var(--ease);
  }

  .handle:hover::after,
  .handle.dragging::after,
  .handle:focus-visible::after {
    background: var(--focus);
  }

  .handle:focus-visible {
    outline: none;
  }

  /* As it moves, the pointer's look and no text selected over the page, nor
     a page's frame taking the pointer. */
  :global(html:has(.handle.dragging)) {
    cursor: col-resize;
    user-select: none;
  }

  :global(html:has(.handle.dragging) iframe) {
    pointer-events: none;
  }
</style>
