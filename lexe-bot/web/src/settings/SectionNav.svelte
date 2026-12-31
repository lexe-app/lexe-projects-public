<script lang="ts">
import { type Snippet, untrack } from "svelte";
import { on } from "svelte/events";
import { prefersReducedMotion } from "svelte/motion";
import { views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import { navbar } from "./navbar.svelte";
// TODO(ai): Remove once the app shows the Settings overview.
import { openSection } from "./open";

import {
  entries,
  inView,
  keepPin,
  type Pin,
  type Section,
  settingsPath,
} from "./sections";

/**
 * Settings' navbar: a link to each section, `section`'s marked, and under
 * that one its subsections, each a button that scrolls to it, with the one in
 * view marked while the page has room to scroll; then `foot`. The subsections
 * are the titles, `h3`, that `box` holds. The page's style shows the navbar
 * where it has the width, which `navbar.shows` says.
 */
let {
  scroller,
  section,
  box,
  foot,
}: {
  /** The page's scrolling box. */
  scroller: HTMLElement;
  section: Section | null;
  /** The box of the section that shows, if one does. */
  box: HTMLElement | null | undefined;
  foot: Snippet;
} = $props();

/** A subsection: its title on the page, and the title's words. */
type Subsection = { heading: HTMLElement; label: string };

let nav: HTMLElement;
const list = $derived(entries(!!views.settings));
let subsections = $state.raw<Subsection[]>([]);
/**
 * Which subsection is in view, as the page last stood. Null while the page has
 * no room to scroll: all of it is in view, so none is marked.
 */
let seen = $state<number | null>(null);
/** The subsection the user last went to, marked for as long as it is kept. */
let pin = $state.raw<Pin | null>(null);
const current = $derived.by(() => {
  if (seen === null) return;
  const pinned = subsections.find(({ heading }) => heading === pin?.heading);
  return (pinned ?? subsections[seen])?.heading;
});

// As the page changes size.
$effect(() => {
  const look = () => {
    navbar.shows = getComputedStyle(nav).display !== "none";
  };
  look();
  const resized = new ResizeObserver(look);
  resized.observe(scroller);
  return () => {
    resized.disconnect();
    navbar.shows = null;
  };
});

/** Notes the subsections, as the page has them. */
function find() {
  const found = [...(box?.querySelectorAll("h3") ?? [])].map((heading) => ({
    heading,
    label: heading.textContent?.trim() ?? "",
  }));
  const same =
    found.length === subsections.length &&
    found.every(
      ({ heading, label }, i) =>
        heading === subsections[i].heading && label === subsections[i].label,
    );
  if (!same) subsections = found;
}

// As another section shows, its cards come and go, or a home is renamed.
$effect(() => {
  pin = null;
  untrack(find);
  if (!box) return;
  const changed = new MutationObserver(find);
  changed.observe(box, {
    characterData: true,
    childList: true,
    subtree: true,
  });
  return () => changed.disconnect();
});

/** Where a subsection begins: its card, or its title if not the card's first. */
function place(heading: HTMLElement): HTMLElement {
  const card = heading.closest<HTMLElement>(".card");
  return card?.querySelector("h3") === heading ? card : heading;
}

/** Notes the subsection in view, if the page has room to scroll. */
function measure() {
  const { scrollTop, clientHeight, scrollHeight } = scroller;
  // The two heights are rounded.
  if (scrollHeight - clientHeight <= 1) {
    seen = null;
    pin = null;
    return;
  }
  const top = scroller.getBoundingClientRect().top;
  const tops = subsections.map(
    ({ heading }) => place(heading).getBoundingClientRect().top - top,
  );
  seen = inView(tops, {
    scrolled: scrollTop,
    height: clientHeight,
    content: scrollHeight,
  });
}

/** `held`, if it is kept as the page last stood. */
function kept(held: Pin): Pin | null {
  if (seen === null) return null;
  return keepPin(held, {
    scrolled: scroller.scrollTop,
    seen,
    headings: subsections.map(({ heading }) => heading),
  });
}

/**
 * Drops a pin whose scroll ended short of it. A wheel on the way has the browser
 * say `scrollend` while the page moves on, so the next frame tells: a scroll by
 * then has replaced the pin, as has a click.
 */
function ended() {
  const held = pin;
  if (!held || held.rest) return;
  // The first is this frame's own.
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      if (pin === held) pin = null;
    }),
  );
}

// As the subsections change, which `measure` reads only if the page has room.
$effect(() => {
  void subsections;
  measure();
});

// As the page scrolls or changes size.
$effect(() => {
  const resized = new ResizeObserver(measure);
  for (const sized of [scroller, ...scroller.children]) resized.observe(sized);
  const offs = [
    on(scroller, "scroll", () => {
      measure();
      if (pin) pin = kept(pin);
    }),
    on(scroller, "scrollend", ended),
  ];
  return () => {
    resized.disconnect();
    for (const off of offs) off();
  };
});

/** How far the navbar's cut edges fade, in pixels: `--fade`. */
const FADE = 32;

// As another entry is marked, where the navbar is taller than its box: scrolls
// the navbar as little as shows the entry whole, clear of the fade.
$effect(() => {
  void [section, current];
  const marked =
    nav.querySelector<HTMLElement>("[aria-current=location]") ??
    nav.querySelector<HTMLElement>("[aria-current]");
  if (!marked) return;
  const top = marked.offsetTop - FADE;
  const bottom = marked.offsetTop + marked.offsetHeight + FADE;
  if (nav.scrollTop > top) nav.scrollTop = top;
  else if (nav.scrollTop + nav.clientHeight < bottom) {
    nav.scrollTop = bottom - nav.clientHeight;
  }
});

/**
 * Scrolls the subsection that `heading` titles up level with the navbar, or as
 * far as it goes, and focuses the title, for the keyboard and a screen reader
 * to follow. The first goes with the page's top, which has the section's title
 * and what it says of the section.
 */
function go(heading: HTMLElement) {
  const stuck = Number.parseFloat(getComputedStyle(nav).top) || 0;
  const offset =
    place(heading).getBoundingClientRect().top -
    scroller.getBoundingClientRect().top;
  const most = scroller.scrollHeight - scroller.clientHeight;
  const first = heading === subsections[0].heading;
  const scrolled = first
    ? 0
    : Math.min(Math.max(scroller.scrollTop + offset - stuck, 0), most);
  // There already, if it needs no scroll.
  pin = kept({ heading, scrolled, nearest: Infinity });
  const behavior = prefersReducedMotion.current ? "instant" : "smooth";
  scroller.scrollTo({ top: scrolled, behavior });
  // A title takes focus only from here and from links.
  heading.tabIndex = -1;
  heading.focus({ preventScroll: true });
}
</script>

<nav aria-label="Settings sections" bind:this={nav}>
  <ul>
    {#each list as entry (entry.section)}
      {@const chosen = entry.section === section}
      <li>
        <a
          href={settingsPath(entry.section)}
          aria-current={chosen ? "page" : undefined}
          onclick={(e) => openSection(e, entry.section)}
        >
          <Icon name={entry.icon} />
          <span>{entry.label}</span>
        </a>
        {#if chosen && subsections.length}
          <ul class="subsections">
            {#each subsections as { heading, label } (heading)}
              <li>
                <button
                  type="button"
                  aria-current={heading === current ? "location" : undefined}
                  onclick={() => go(heading)}
                >
                  <span data-label={label}>{label}</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </li>
    {/each}
  </ul>
  <div class="foot">{@render foot()}</div>
</nav>

<style>
  /* How far each end of the navbar is cut: 0 with nothing past it, rising to 1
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
   * neither does while all fits. The navbar has no border to keep, so the mask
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

  .foot {
    margin-top: var(--space-4);
  }

  a,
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
    font-size: var(--fs-sm);
    font-weight: 400;
    text-decoration: none;
  }

  a :global(svg) {
    color: var(--text-muted);
  }

  span {
    overflow: hidden;
    line-height: 2rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  a:hover {
    background: var(--surface-2);
    color: var(--text-strong);
  }

  /* As the sidebar's chats. */
  a[aria-current] {
    background: var(--surface-3);
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  a:is(:hover, [aria-current]) :global(svg) {
    color: inherit;
  }

  :is(a, button):focus-visible {
    outline-offset: -2px;
  }

  /* Under their section, from the edge of its name, past its 16px icon. */
  .subsections {
    gap: 0;
    margin: var(--space-1) 0;
  }

  .subsections button {
    height: 1.75rem;
    /* Less than a section's, for the longest title to fit in bold. */
    padding-right: var(--space-2);
    padding-left: calc(var(--space-3) + 16px + var(--space-2));
    font-size: 0.8125rem;
  }

  .subsections span {
    line-height: 1.75rem;
    /* In the width it has in bold, from its start in either weight. */
    text-align: start;
  }

  /* As wide as the label is in bold, so that nothing moves as it turns bold. */
  .subsections span::after {
    display: block;
    height: 0;
    overflow: hidden;
    font-weight: var(--fw-strong);
    visibility: hidden;
    content: attr(data-label);
  }

  .subsections button:is(:hover, [aria-current]) {
    background: none;
    color: var(--text);
  }

  /* The one in view. */
  .subsections [aria-current] {
    font-weight: var(--fw-strong);
  }
</style>
