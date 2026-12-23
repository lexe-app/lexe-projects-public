<script lang="ts">
import { on } from "svelte/events";
import { prefersReducedMotion } from "svelte/motion";
import { canNotify } from "../lib/notices.svelte";
import { views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import { depositLines } from "./deposit";
import { type Entry, entries, inView, keepPin, type Pin } from "./sections";

/**
 * Settings' sections, with their cards and the homes under them, each a
 * button that goes to it, with the one in view of `scroller`, the page's
 * scrolling box, marked. The page shows it where it has the width.
 */
let { scroller }: { scroller: HTMLElement } = $props();

let nav: HTMLElement;
const list = $derived.by(() => {
  const { settings, homes } = views;
  const away = !!settings && depositLines(settings, null).length > 0;
  const notifications = canNotify();
  return entries({ settings: !!settings, away, notifications }, homes);
});
/** Each entry, those under it after it, in the page's order. */
const flat = $derived(list.flatMap((entry) => [entry, ...(entry.under ?? [])]));
/** The entry in view, as the page last stood. */
let seen = $state<string>();
/** The entry the user last went to, in view until they scroll. */
let pin = $state<Pin | null>(null);
const current = $derived(
  pin && flat.some((entry) => entry.id === pin?.id) ? pin.id : seen,
);

/** The section or card that `id` heads, or the home it names. */
function place(id: string) {
  return document.getElementById(id)?.closest("section, li");
}

/** Notes the entry in view. */
function measure() {
  const top = scroller.getBoundingClientRect().top;
  const tops = flat.map(
    (entry) => (place(entry.id)?.getBoundingClientRect().top ?? Infinity) - top,
  );
  const view = {
    scrolled: scroller.scrollTop,
    height: scroller.clientHeight,
    content: scroller.scrollHeight,
  };
  seen = flat[inView(tops, view)]?.id;
}

// As the entries change, with a home added or removed, or the sections that
// come with the account's settings.
$effect(measure);

// As the page scrolls or changes size. A wheel or a touch is the user's own
// scroll, even on the way to an entry, and so is one that ends elsewhere.
$effect(() => {
  const resized = new ResizeObserver(measure);
  for (const box of [scroller, ...scroller.children]) resized.observe(box);
  const offs = [
    on(scroller, "scroll", () => {
      if (pin) pin = keepPin(pin, scroller.scrollTop);
      measure();
    }),
    on(scroller, "scrollend", () => {
      if (!pin?.there) pin = null;
    }),
    on(scroller, "wheel", () => (pin = null), { passive: true }),
    on(scroller, "touchmove", () => (pin = null), { passive: true }),
  ];
  return () => {
    resized.disconnect();
    for (const off of offs) off();
  };
});

/** How far the nav's cut edges fade, in pixels: `--fade`. */
const FADE = 32;

// As another entry is marked, where the nav is taller than its box: scrolls
// the nav as little as shows the entry whole, clear of the fade.
$effect(() => {
  if (!current) return;
  const marked = nav.querySelector<HTMLElement>("[aria-current]");
  if (!marked) return;
  const top = marked.offsetTop - FADE;
  const bottom = marked.offsetTop + marked.offsetHeight + FADE;
  if (nav.scrollTop > top) nav.scrollTop = top;
  else if (nav.scrollTop + nav.clientHeight < bottom) {
    nav.scrollTop = bottom - nav.clientHeight;
  }
});

/**
 * Scrolls `entry`'s place up level with the nav, or as far as it goes, and
 * focuses its heading, for the keyboard and a screen reader to follow.
 */
function go(entry: Entry) {
  const heading = document.getElementById(entry.id);
  const target = place(entry.id);
  if (!heading || !target) return;
  const stuck = Number.parseFloat(getComputedStyle(nav).top) || 0;
  const offset =
    target.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
  const most = scroller.scrollHeight - scroller.clientHeight;
  const scrolled = Math.min(
    Math.max(scroller.scrollTop + offset - stuck, 0),
    most,
  );
  // There already, if it needs no scroll.
  pin = keepPin({ id: entry.id, scrolled, there: false }, scroller.scrollTop);
  const behavior = prefersReducedMotion.current ? "instant" : "smooth";
  scroller.scrollTo({ top: scrolled, behavior });
  heading.focus({ preventScroll: true });
}
</script>

<nav aria-label="Settings sections" bind:this={nav}>
  <ul>
    {#each list as entry (entry.id)}
      <li>
        {@render button(entry)}
        {#if entry.under?.length}
          <ul class="under">
            {#each entry.under as under (under.id)}
              <li>{@render button(under)}</li>
            {/each}
          </ul>
        {/if}
      </li>
    {/each}
  </ul>
</nav>

{#snippet button(entry: Entry)}
  <button
    type="button"
    aria-current={entry.id === current ? "location" : undefined}
    onclick={() => go(entry)}
  >
    <Icon name={entry.icon} />
    <span>{entry.label}</span>
  </button>
{/snippet}

<style>
  /* How far each end of the nav is cut: 0 with nothing past it, rising to 1
   * over its first `--fade`. */
  @property --cut-top {
    syntax: "<number>";
    inherits: false;
    initial-value: 0;
  }

  @property --cut-bottom {
    syntax: "<number>";
    inherits: false;
    initial-value: 0;
  }

  nav {
    --fade: 2rem;

    position: sticky;
    top: var(--space-4);
    align-self: start;
    /* The window's, less the page's head and the gap above and below, so its
     * last entry shows before the page has scrolled too. */
    max-height: calc(100dvh - 3.5rem - var(--space-8));
    /* The first entry's words level with the first section's title, a line
     * of `--fs-lg` at 1.25, and the icons at the column's edge, their hover
     * and mark past it. */
    margin: calc(var(--space-4) - (2rem - 1.25 * var(--fs-lg)) / 2) 0 0
      calc(-1 * var(--space-3));
    overflow-y: auto;
  }

  /* As a `.sideways` box's sides: an end with more past it fades out, and
   * neither does while all fits. The nav has no border to keep, so the mask
   * is on the box itself, and stays as its content scrolls. */
  @supports (animation-timeline: scroll()) {
    nav {
      mask-image: linear-gradient(
        to bottom,
        rgb(0 0 0 / calc(1 - var(--cut-top))),
        #000 var(--fade),
        #000 calc(100% - var(--fade)),
        rgb(0 0 0 / calc(1 - var(--cut-bottom)))
      );
      animation:
        1ms linear both cut-top,
        1ms linear both cut-bottom;
      animation-timeline: scroll(self y);
      animation-range:
        0 min(var(--fade), 100%),
        max(0%, 100% - var(--fade)) 100%;
    }
  }

  /* Without them, a faint shadow, which covers in the page's colour scroll
   * over at either end. */
  @supports not (animation-timeline: scroll()) {
    nav {
      --edge: rgb(13 16 17 / 0.05);
      background:
        linear-gradient(to bottom, var(--bg) 50%, transparent) left top / 100%
        var(--fade) no-repeat local,
        linear-gradient(to top, var(--bg) 50%, transparent) left bottom / 100%
        var(--fade) no-repeat local,
        linear-gradient(to bottom, var(--edge), transparent) left top / 100%
        1rem no-repeat scroll,
        linear-gradient(to top, var(--edge), transparent) left bottom / 100%
        1rem no-repeat scroll;
    }

    :global(:root[data-theme="dark"]) nav {
      --edge: rgb(0 0 0 / 0.3);
    }
  }

  @keyframes cut-top {
    to {
      --cut-top: 1;
    }
  }

  @keyframes cut-bottom {
    from {
      --cut-bottom: 1;
    }
    to {
      --cut-bottom: 0;
    }
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .under {
    margin-top: 2px;
  }

  button {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    gap: var(--space-2);
    width: 100%;
    height: 2rem;
    padding: 0 var(--space-3);
    border: 0;
    border-radius: var(--radius);
    background: none;
    color: var(--text-2);
    font-weight: 400;
  }

  button :global(svg) {
    color: var(--text-muted);
  }

  span {
    overflow: hidden;
    line-height: 2rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .under button {
    padding-left: var(--space-6);
  }

  button:hover {
    background: var(--surface-2);
    color: var(--text-strong);
  }

  /* As the sidebar's chats. */
  button[aria-current] {
    background: var(--surface-3);
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  button:is(:hover, [aria-current]) :global(svg) {
    color: inherit;
  }

  button:focus-visible {
    outline-offset: -2px;
  }
</style>
