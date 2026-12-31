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
 * the checked one. The keys pass over a disabled item. Choosing an item
 * closes the menu. It opens downward, or upward where only that fits, and
 * moves sideways to stay inside the page. While `busy` it can't be opened.
 */
let {
  label,
  trigger,
  triggerClass = "ghost trigger",
  triggerLabel = label,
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

/** The items the keys move between: those not disabled. */
function items(): HTMLElement[] {
  const selector = '[role^="menuitem"]:not(:disabled)';
  return [...(menu?.querySelectorAll<HTMLElement>(selector) ?? [])];
}

async function show() {
  shift = 0;
  open = true;
  await tick();
  keepInside();
  await place();
  const checked = menu?.querySelector<HTMLElement>(
    '[aria-checked="true"]:not(:disabled)',
  );
  (checked ?? items()[0] ?? menu)?.focus();
}

/**
 * Moves the menu sideways where it would pass an edge of the page, to the
 * 1rem margin that popups' widths leave (`calc(100vw - 2rem)`).
 */
function keepInside() {
  if (!menu) return;
  const page = document.documentElement;
  const margin = parseFloat(getComputedStyle(page).fontSize);
  shift = shiftInside(menu.getBoundingClientRect(), page.clientWidth, margin);
}

/**
 * Opens the menu downward if it fits there, else upward if it fits there.
 * Where it fits neither way, as under the last row of a short list, it opens
 * downward if its scrolling ancestors can scroll it into view, else upward.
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
  up = !below && !fits(menu);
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

/** Arrow keys move between items; Escape closes; Tab leaves. */
function navigate(e: KeyboardEvent) {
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
    all[next[e.key]]?.focus();
  } else if (e.key === "Escape") {
    e.preventDefault();
    hide();
  } else if (e.key === "Tab") {
    hide({ refocus: false });
  }
}

// Close on a click elsewhere.
$effect(() => {
  if (!open) return;
  return dismissOnOutsidePointer(root, () => hide({ refocus: false }));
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
    class={triggerClass}
    aria-label={triggerLabel}
    aria-describedby={triggerDescriptionId}
    aria-haspopup="menu"
    aria-expanded={open}
    aria-disabled={busy || undefined}
    aria-busy={busy || undefined}
    {disabled}
    onclick={() => (open ? hide() : show())}
  >
    {#if trigger}{@render trigger()}{:else}<Icon name="more" size={20} />{/if}
  </button>
  {#if open}
    <!-- Item clicks bubble up and close the menu. -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      bind:this={menu}
      class={["menu items", align, up && "up"]}
      style:translate={shift ? `${shift}px 0` : undefined}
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
