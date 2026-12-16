<script lang="ts" module>
/** An item for the list to show at the top of its view. */
export interface Jump {
  key: string;
  mark: boolean;
}
</script>

<script lang="ts" generics="T">
import {
  elementScroll,
  observeElementOffset,
  observeElementRect,
  Virtualizer,
  type VirtualizerOptions,
} from "@tanstack/virtual-core";
import { type Snippet, untrack } from "svelte";

/**
 * A chat's list: it renders only the items near the viewport, follows the
 * end while the items there change or the last one grows, and stops
 * following once the user scrolls up, until they scroll back down. Items
 * above the viewport that turn out taller or shorter than estimated don't
 * move what is on screen. TanStack Virtual's core does the measuring and
 * anchoring.
 */
let {
  items,
  key,
  label,
  atEnd = $bindable(true),
  jump = $bindable(null),
  row,
}: {
  items: readonly T[];
  key: (item: T) => string;
  label: string;
  /** Whether the list is scrolled to its end, and so follows it. */
  atEnd?: boolean;
  /**
   * An item to show at the top of the view, in place of the end as the list
   * mounts, or later: its key, and whether it shows marked for a moment. The
   * list takes it, setting it back to null, and ignores one no item has.
   */
  jump?: Jump | null;
  row: Snippet<[item: T, index: number]>;
} = $props();

/** How near the end, in px, counts as at it. */
const END_THRESHOLD = 32;
/** An item's height before it is measured, in px. */
const ESTIMATE = 160;
/** How long an item jumped to shows marked, in ms. */
const MARK_MS = 2000;
/**
 * Space before the first item and after the last, and above an item jumped
 * to, in px.
 */
const PADDING = 24;

let scroller: HTMLElement;
let sizer: HTMLElement;
/**
 * Watches the item a toggle was pressed in, while the list keeps its top in
 * place as it opens or closes, until the virtualizer has measured it.
 */
let held: ResizeObserver | null = null;
/** Bumped as the virtualizer changes, to rerender. */
let version = $state(0);

/**
 * Sets the list's height. The virtualizer moves the scroll inside its resize
 * observer, which the browser clamps to the old height unless the list has
 * grown by then, so this runs there too and not only on the next render.
 */
function size() {
  const height = `${virtualizer.getTotalSize()}px`;
  if (sizer.style.height !== height) sizer.style.height = height;
}

function onChange() {
  version++;
  if (sizer) size();
}

function options(): VirtualizerOptions<HTMLElement, HTMLElement> {
  return {
    count: items.length,
    getScrollElement: () => scroller ?? null,
    estimateSize: () => ESTIMATE,
    getItemKey: (index) => key(items[index]),
    scrollToFn: elementScroll,
    observeElementRect,
    observeElementOffset,
    overscan: 6,
    paddingStart: PADDING,
    paddingEnd: PADDING,
    scrollPaddingStart: PADDING,
    anchorTo: held ? "start" : "end",
    scrollEndThreshold: END_THRESHOLD,
    onChange,
  };
}

const virtualizer = new Virtualizer(options());

/** The items' count and last key, as of the last update. */
let end: { count: number; last: string | undefined } | undefined;
/** The end changed while the list was at it, so the list scrolls to it. */
let follow = false;

// Takes new items before the render, so that the range covers them. A list
// at its end follows a change of its count or last key: an item added after
// the last, one in the last's place (a chat's block in place of its status
// row), or one put before it. The virtualizer's own `followOnAppend` follows
// only the first.
$effect.pre(() => {
  const last = items.length ? key(items[items.length - 1]) : undefined;
  if (end && (end.count !== items.length || end.last !== last)) {
    follow ||= virtualizer.isAtEnd(END_THRESHOLD);
  }
  end = { count: items.length, last };
  virtualizer.setOptions(options());
});

const rows = $derived.by(() => {
  void version;
  void items;
  return virtualizer.getVirtualItems();
});

// As it mounts, a list that starts with items starts at its end, or at the
// item it is to jump to; one that starts empty follows the items as they come.
$effect(() =>
  untrack(() => {
    const unmount = virtualizer._didMount();
    size();
    virtualizer._willUpdate();
    if (!takeJump()) virtualizer.scrollToEnd();
    return unmount;
  }),
);

$effect(() => {
  if (jump) untrack(takeJump);
});

// After each render: attach to the scroller, and apply the scroll that keeps
// the end or the anchor in place.
$effect(() => {
  void version;
  void items;
  size();
  virtualizer._willUpdate();
  if (follow) {
    follow = false;
    virtualizer.scrollToEnd();
  }
  atEnd = virtualizer.isAtEnd(END_THRESHOLD);
});

/** Whether the list was at its end as of the last scroll. */
let stuck = true;

/** The key of the item jumped to, while it shows marked. */
let marked = $state<string | null>(null);
let unmark: ReturnType<typeof setTimeout> | undefined;

/**
 * Takes `jump`: scrolls so that its item's top shows near the top of the
 * view, where the list stops following its end, even for the update that
 * brought the item, and marks it if asked. Returns whether the list has the
 * item.
 */
function takeJump(): boolean {
  const to = jump;
  const index = to ? items.findIndex((item) => key(item) === to.key) : -1;
  if (to && index >= 0) {
    stuck = false;
    follow = false;
    virtualizer.scrollToIndex(index, { align: "start" });
    if (to.mark) {
      marked = to.key;
      clearTimeout(unmark);
      unmark = setTimeout(() => (marked = null), MARK_MS);
    }
  }
  jump = null;
  return index >= 0;
}

/**
 * Keeps the item in which a toggle was pressed where it is as it opens or
 * closes what is under the toggle. At its end, the list keeps its end in
 * place as an item resizes, which would push the toggle up out of view; so
 * it anchors at its start until the virtualizer, whose observer was made
 * first and so is told first, has measured the item.
 */
function hold(event: MouseEvent) {
  const toggle = (event.target as Element).closest("[aria-expanded]");
  const item = toggle?.closest("li[data-index]");
  if (!item || !scroller.contains(item)) return;
  held?.disconnect();
  held = new ResizeObserver(release);
  held.observe(item);
  virtualizer.setOptions(options());
}

// The list itself is not for clicking, so this listens here, not in the
// markup.
$effect(() => {
  scroller.addEventListener("click", hold);
  return () => scroller.removeEventListener("click", hold);
});

/** Lets the list keep its end in place again, if it is at it. */
function release() {
  held?.disconnect();
  held = null;
  virtualizer.setOptions(options());
  stuck = virtualizer.isAtEnd(END_THRESHOLD);
}

/**
 * Chrome can report a scroll a frame late, once the list is taken down and
 * `scroller` unset, so this reads the element the event came to.
 */
function onscroll(event: Event & { currentTarget: HTMLElement }) {
  const { scrollHeight, scrollTop, clientHeight } = event.currentTarget;
  stuck = scrollHeight - scrollTop - clientHeight <= END_THRESHOLD;
}

/**
 * A hidden page gets no scroll events, so after its first follow the list
 * loses track of where it is. As the page shows again, a list that was at
 * its end as of its last scroll goes back to it.
 */
function onvisibilitychange() {
  if (document.visibilityState === "visible" && stuck) {
    virtualizer.scrollToEnd();
  }
}

// The virtualizer keeps the end in place as items resize, but not as the
// list itself does, such as when the composer grows or a keyboard opens.
$effect(() => {
  const observer = new ResizeObserver(() => {
    if (stuck) virtualizer.scrollToEnd();
  });
  observer.observe(scroller);
  return () => {
    observer.disconnect();
    held?.disconnect();
    clearTimeout(unmark);
  };
});

/** Measures each row as it mounts, and as it resizes. */
function measure(element: HTMLElement) {
  virtualizer.measureElement(element);
  return () => virtualizer.measureElement(null);
}

/** Scrolls to the end, where the list follows new items again. */
export function scrollToEnd(behavior: "auto" | "smooth" = "auto") {
  virtualizer.scrollToEnd({ behavior });
}

</script>

<svelte:document {onvisibilitychange} />

<section
  class="scroller"
  bind:this={scroller}
  {onscroll}
  aria-label={label}
  tabindex="-1"
>
  <div class="sizer" bind:this={sizer}>
    <ul class="window" style:transform="translateY({rows[0]?.start ?? 0}px)">
      {#each rows as virtual (virtual.key)}
        <li
          class={[virtual.key === marked && "marked"]}
          aria-posinset={virtual.index + 1}
          aria-setsize={items.length}
          data-index={virtual.index}
          {@attach measure}
        >
          {@render row(items[virtual.index], virtual.index)}
        </li>
      {/each}
    </ul>
  </div>
</section>

<style>
  .scroller {
    position: relative;
    height: 100%;
    overflow-y: auto;
    overflow-anchor: none;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
  }

  .scroller:focus-visible {
    outline-offset: -2px;
  }

  .sizer {
    position: relative;
    width: 100%;
  }

  .window {
    position: absolute;
    top: 0;
    left: 0;
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* The item jumped to: a background that fades, or with reduced motion
   * stays still until the mark goes. */
  .marked {
    background: var(--accent-soft);
    animation: unmark 2s ease-in forwards;
  }

  @keyframes unmark {
    to {
      background: transparent;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .marked {
      animation: none;
    }
  }
</style>
