<script lang="ts">
import Icon from "../ui/Icon.svelte";
import type { IconName } from "../ui/icons";
import { pagerNumbers } from "./files";

/**
 * The pages of a folder's list: Previous, the page numbers, then Next, each
 * a link that `go` follows. The page shown is no link, nor a step past
 * either end, which stays in place, disabled, so that the pager holds still.
 */
let {
  current,
  count,
  href,
  go,
}: {
  /** The page shown, from 1. */
  current: number;
  /** How many pages there are. */
  count: number;
  /** The address of page `n`. */
  href: (n: number) => string;
  /** Follows a click on a link to `to`. */
  go: (e: MouseEvent, to: string) => void;
} = $props();
</script>

<!-- Previous or Next, to page `n`: where the pager is narrow, its chevron
alone, its word still its label. -->
{#snippet step(n: number, label: string, icon: IconName)}
  {@const to = n >= 1 && n <= count ? href(n) : undefined}
  <a
    class="step"
    href={to}
    role={to ? undefined : "link"}
    aria-disabled={to ? undefined : "true"}
    onclick={(e) => to && go(e, to)}
  >
    <Icon name={icon} size={16} />
    <span class="label">{label}</span>
  </a>
{/snippet}

<nav class="pager" aria-label="Pages">
  {@render step(current - 1, "Previous", "chevron-left")}
  <ol>
    {#each pagerNumbers(current, count) as n, i (n ?? `gap-${i}`)}
      <li>
        {#if n === null}
          <span class="gap">…</span>
        {:else if n === current}
          <span aria-current="page">{n}</span>
        {:else}
          {@const to = href(n)}
          <a href={to} onclick={(e) => go(e, to)}>{n}</a>
        {/if}
      </li>
    {/each}
  </ol>
  {@render step(current + 1, "Next", "chevron")}
</nav>

<style>
  /* Previous at the start, Next at the end, and the numbers in the middle,
     on one row. */
  .pager {
    /* Where the glyphs of the list's rows fall from its edges, for the
       chevrons to line up with: a file's 16px icon, its path from 5/24 of
       it in, past the list's border and an entry's padding; and the "⋯",
       20px in the middle of its menu's button, `--menu` wide, its dots to
       3.75/24 of it from its end, past a row's padding. */
    --menu: 2.25rem;
    --glyph-start: calc(1px + var(--space-4) + 16px * 5 / 24);
    --glyph-end: calc(
      1px + var(--space-2) + (var(--menu) - 20px) / 2 + 20px * 3.75 / 24
    );
    container: pager / inline-size;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
  }

  /* As the menu's button widens on a phone (Menu.svelte). */
  @media (max-width: 639px) {
    .pager {
      --menu: 2.75rem;
    }
  }

  /* The numbers, the row's gap each side of them. */
  ol {
    display: flex;
    gap: var(--space-1);
    margin: 0 var(--space-2);
    padding: 0;
    list-style: none;
  }

  /* Previous, Next, a page's number, or a run left out. */
  .step,
  li > * {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    justify-content: center;
    min-width: 2.25rem;
    height: 2.25rem;
    padding: 0 var(--space-2);
    border-radius: var(--radius);
    color: var(--text);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
    font-variant-numeric: tabular-nums;
    text-decoration: none;
  }

  a[href]:hover {
    background: var(--surface-2);
    color: var(--text-strong);
  }

  /* Outlined as a secondary button is, apart from a number's hover. */
  [aria-current="page"] {
    border: 1px solid var(--border-strong);
    color: var(--text-strong);
    font-weight: var(--fw-strong);
  }

  /* As a disabled button looks. */
  [aria-disabled="true"] {
    opacity: 0.45;
  }

  /* Previous, from the list's edge, its chevron's path starting over the
     rows' icons. */
  .step {
    /* The chevron's size, and how far in from either end its path is: 9/24
       of it. */
    --chevron: 16px;
    --inset: calc(var(--chevron) * 9 / 24);
    justify-content: flex-start;
    justify-self: start;
    padding: 0 var(--space-3) 0 calc(var(--glyph-start) - var(--inset));
  }

  .step > :global(svg) {
    width: var(--chevron);
    height: var(--chevron);
  }

  /* Next, to the list's edge, its chevron after its word, its path ending
     over the rows' "⋯". */
  .step:last-child {
    flex-direction: row-reverse;
    justify-self: end;
    padding: 0 calc(var(--glyph-end) - var(--inset)) 0 var(--space-3);
  }

  .gap {
    min-width: 1.25rem;
    padding: 0;
    color: var(--text-muted);
  }

  /* Too narrow for the words beside seven numbers, which take about 29rem:
     the chevrons alone, larger, each in a box of at least 2.25rem. */
  @container pager (width < 30rem) {
    .step {
      --chevron: 20px;
      padding-right: 0;
    }

    .step:last-child {
      padding-left: 0;
    }

    .label {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }

  /* Too narrow for the widest rows at full size, six numbers and a run left
     out, up to 100 pages, as `1 2 3 4 5 … 100`, which take 356px: their
     gaps closer, so that they take 336px. */
  @container pager (width < 22.3125rem) {
    ol {
      gap: calc(var(--space-1) / 2);
      margin: 0 var(--space-1);
    }
  }

  /* Too narrow for those even so: no gaps, and the numbers and steps
     narrower, each still at least 2rem wide, so that they take 281px, as a
     320px phone's pager is 288px. */
  @container pager (width < 21.125rem) {
    ol {
      gap: 0;
      margin: 0;
    }

    .step,
    li > * {
      min-width: 2rem;
    }

    li > * {
      padding: 0 var(--space-1);
    }

    .gap {
      min-width: 1rem;
    }
  }
</style>
