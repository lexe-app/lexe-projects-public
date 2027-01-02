<script lang="ts">
import { type Snippet, tick } from "svelte";
import { dismissOnOutsidePointer } from "./dismiss";
import Icon from "./Icon.svelte";
import { shiftInside } from "./place";

/**
 * A button that opens a menu of actions: a "⋯" icon, or the `trigger` snippet
 * styled by `triggerClass`. Render each action as a `<button type="button"
 * role="menuitem">` (or a link with that role); add `class="danger"` for
 * destructive ones. A choice of one among several takes
 * `role="menuitemradio"` and `aria-checked` instead, and the menu opens on
 * the checked one. Down and Up open it too; in it, the arrows move between
 * items, and typing goes to the next that starts with what is typed, as in a
 * native select. The keys pass over a disabled item. Choosing an item closes
 * the menu. It opens downward, or upward where only that fits, or over the
 * page where neither does, and moves sideways to stay inside the page. While
 * `busy` it can't be opened.
 */
let {
  label,
  trigger,
  triggerClass = "ghost trigger",
  triggerLabel = label,
  triggerId,
  triggerDescriptionId,
  align = "end",
  disabled = false,
  busy = false,
  below = false,
  button = $bindable(),
  children,
}: {
  label: string;
  trigger?: Snippet;
  /** The trigger button's classes, in place of the "⋯" style. */
  triggerClass?: string;
  /** The trigger's label, if not `label`, as when it names a pick. */
  triggerLabel?: string;
  /** The trigger's `id`, for a `<label for>`. */
  triggerId?: string;
  /** The element that supplies the trigger's accessible description. */
  triggerDescriptionId?: string;
  /** The trigger's edge the menu lines up with. */
  align?: "start" | "end";
  disabled?: boolean;
  /**
   * Its choices wait on something. The trigger says so to a screen reader
   * and does nothing, but isn't disabled, so that the focus stays on it.
   */
  busy?: boolean;
  /** Keep the menu below its trigger so it leaves the preceding content visible. */
  below?: boolean;
  button?: HTMLButtonElement;
  children: Snippet;
} = $props();

let open = $state(false);
let root: HTMLElement;
let menu = $state<HTMLElement>();
let up = $state(false);
/** How far the menu moves sideways, in pixels, to stay inside the page. */
let shift = $state(0);
/** Where it stands in the window, over the page, as CSS. */
let over = $state<{ inset: string; width: string } | null>(null);

/** How long after a letter the next still adds to it, in milliseconds. */
const TYPING_PAUSE = 500;
/** What was typed in the menu, in lower case, and when it last grew. */
let typed = { text: "", at: 0 };

/** The items the keys move between: those not disabled. */
function items(): HTMLElement[] {
  const selector = '[role^="menuitem"]:not(:disabled)';
  return [...(menu?.querySelectorAll<HTMLElement>(selector) ?? [])];
}

/** Focuses `item`, whole in view: a browser may leave a part of it cut. */
function goTo(item?: HTMLElement) {
  item?.focus();
  item?.scrollIntoView({ block: "nearest" });
}

async function show() {
  shift = 0;
  over = null;
  typed.text = "";
  open = true;
  await tick();
  keepInside();
  await place();
  const checked = menu?.querySelector<HTMLElement>(
    '[aria-checked="true"]:not(:disabled)',
  );
  goTo(checked ?? items()[0] ?? menu);
}

/**
 * Moves the menu sideways where it would pass an edge of the page, to the
 * 1rem margin that popups' widths leave (`calc(100vw - 2rem)`).
 */
function keepInside() {
  if (!menu) return;
  const { clientWidth } = document.documentElement;
  shift = shiftInside(menu.getBoundingClientRect(), clientWidth, margin());
}

/** 1rem, in pixels. */
function margin(): number {
  return parseFloat(getComputedStyle(document.documentElement).fontSize);
}

/**
 * Opens the menu downward if it fits there, else upward if it fits there.
 * Where it fits neither way, as under the last row of a short list, it opens
 * downward if its scrolling ancestors can scroll it into view, else over the
 * page.
 */
async function place() {
  up = false;
  await tick();
  if (!menu || fits(menu)) return;
  if (!below) {
    up = true;
    await tick();
    if (fits(menu)) return;
    up = false;
    await tick();
  }
  // Its drop starts it higher, which would cut the scroll short, so it
  // appears in place instead.
  for (const animation of menu.getAnimations()) animation.finish();
  menu.scrollIntoView({ block: "nearest" });
  if (!fits(menu)) await float(menu);
}

/**
 * Lifts the menu out of the ancestors that cut it, by the trigger still, as
 * tall as it is or as the window lets it be.
 */
async function float(menu: HTMLElement) {
  const { left, width, height } = menu.getBoundingClientRect();
  // The list may scroll back once the menu no longer lengthens it.
  over = { inset: "0 auto auto 0", width: `${width}px` };
  await tick();
  menu.showPopover?.();
  const bottom = button?.getBoundingClientRect().bottom ?? 0;
  const top = Math.min(bottom, innerHeight - margin() - height);
  over.inset = `${Math.max(margin(), top)}px auto auto ${left}px`;
  await tick();
}

/** Whether `el` lies inside the viewport and every scrolling ancestor. */
function fits(el: HTMLElement): boolean {
  let [top, bottom] = [0, innerHeight];
  for (let a = el.parentElement; a; a = a.parentElement) {
    if (getComputedStyle(a).overflowY !== "visible") {
      const shown = a.getBoundingClientRect();
      top = Math.max(top, shown.top);
      bottom = Math.min(bottom, shown.bottom);
    }
  }
  const box = el.getBoundingClientRect();
  return box.top >= top && box.bottom <= bottom;
}

function hide({ refocus = true } = {}) {
  open = false;
  if (refocus) button?.focus();
}

/** Opens the menu from its trigger, where a page would scroll. */
function openByKey(e: KeyboardEvent) {
  if (open || (e.key !== "ArrowDown" && e.key !== "ArrowUp")) return;
  if (e.ctrlKey || e.metaKey) return;
  e.preventDefault();
  show();
}

/**
 * Adds a typed letter to those held, and focuses the item whose words start
 * with them: the focused one or the next, around the end. One letter, or the
 * same one again and again, goes on to the next item that starts with it. A
 * space is a letter only while some are held. Returns whether it took the
 * key.
 */
function typeAhead(e: KeyboardEvent): boolean {
  if (e.key.length !== 1 || e.ctrlKey || e.metaKey || e.altKey) return false;
  const now = Date.now();
  const held = now - typed.at < TYPING_PAUSE ? typed.text : "";
  if (e.key === " " && !held) return false;
  const text = held + e.key.toLowerCase();
  typed = { text, at: now };

  const repeated = [...text].every((letter) => letter === text[0]);
  const sought = repeated ? text[0] : text;
  const all = items();
  const at = all.indexOf(document.activeElement as HTMLElement);
  const from = repeated ? at + 1 : Math.max(at, 0);
  const starts = (item: HTMLElement) =>
    item.textContent?.trim().toLowerCase().startsWith(sought);
  goTo([...all.slice(from), ...all.slice(0, from)].find(starts));
  return true;
}

/** Arrow keys and typing move between items; Escape closes; Tab leaves. */
function navigate(e: KeyboardEvent) {
  if (typeAhead(e)) {
    // A space typed would press the item.
    e.preventDefault();
    return;
  }
  const all = items();
  const at = all.indexOf(document.activeElement as HTMLElement);
  const next: Record<string, number> = {
    ArrowDown: (at + 1) % all.length,
    ArrowUp: (at - 1 + all.length) % all.length,
    Home: 0,
    End: all.length - 1,
  };
  if (e.key in next) {
    e.preventDefault();
    goTo(all[next[e.key]]);
  } else if (e.key === "Escape") {
    e.preventDefault();
    hide();
  } else if (e.key === "Tab") {
    hide({ refocus: false });
  }
}

// Close on a click elsewhere. A click on the trigger's label is one on the
// trigger, which closes it: closed here first, it would open again.
$effect(() => {
  if (!open) return;
  const own = [root, ...(button?.labels ?? [])];
  return dismissOnOutsidePointer(own, () => hide({ refocus: false }));
});

// It is never open while it waits: a press then opens nothing, and an open
// menu closes.
$effect(() => {
  if (busy && open) hide();
});
</script>

<div class="menu-root" bind:this={root}>
  <button
    bind:this={button}
    type="button"
    id={triggerId}
    class={triggerClass}
    aria-label={triggerLabel}
    aria-describedby={triggerDescriptionId}
    aria-haspopup="menu"
    aria-expanded={open}
    aria-disabled={busy || undefined}
    aria-busy={busy || undefined}
    {disabled}
    onclick={() => (open ? hide() : show())}
    onkeydown={openByKey}
  >
    {#if trigger}{@render trigger()}{:else}<Icon name="more" size={20} />{/if}
  </button>
  {#if open}
    <!-- Item clicks bubble up and close the menu. -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      bind:this={menu}
      class={["menu items", align, up && "up", over && "over"]}
      popover={over ? "manual" : undefined}
      style:translate={shift && !over ? `${shift}px 0` : undefined}
      style:inset={over?.inset}
      style:width={over?.width}
      role="menu"
      tabindex="-1"
      aria-label={label}
      onkeydown={navigate}
      onclick={(e) => {
        if ((e.target as Element).closest('[role^="menuitem"]')) hide();
      }}
    >
      {@render children()}
    </div>
  {/if}
</div>

<style>
  .menu-root {
    position: relative;
  }

  .trigger {
    width: 2.25rem;
    height: 2.25rem;
    padding: 0;
    color: var(--text-muted);
  }

  .trigger:hover,
  .trigger[aria-expanded="true"] {
    color: var(--text-strong);
  }

  /* `.menu` (app.css) draws the popover; this places it under the trigger. */
  .items {
    position: absolute;
    top: calc(100% + var(--space-1));
    z-index: 20;
    /* Placed at once, before the focus scrolls to it: with reduced motion,
       app.css gives every property a moment's transition. */
    transition: none;
    animation: drop var(--dur-fast) var(--ease);
  }

  .items.start {
    left: 0;
  }

  .items.end {
    right: 0;
  }

  .items.up {
    top: auto;
    bottom: calc(100% + var(--space-1));
  }

  .items.over {
    position: fixed;
    max-height: calc(100dvh - 2rem);
    margin: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .items :global([role^="menuitem"]:focus-visible) {
    outline: none;
    background: var(--surface-2);
  }

  .items :global([role="menuitem"].danger:is(:hover, :focus-visible)) {
    background: var(--bad-soft);
  }

  @media (max-width: 639px) {
    .trigger,
    .items :global([role^="menuitem"]) {
      height: 2.75rem;
    }

    .trigger {
      width: 2.75rem;
    }
  }
</style>
