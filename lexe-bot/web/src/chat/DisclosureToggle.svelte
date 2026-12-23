<script lang="ts">
import type { Snippet } from "svelte";
import Icon from "../ui/Icon.svelte";
import { expanded } from "./expanded.svelte";

/**
 * The button that shows or hides what `controls` identifies: `children` as
 * its label, then a chevron, which turns to where that shows: down, or `up`
 * for what shows above the button. A press keeps the choice by block `key`.
 */
let {
  key,
  shown,
  controls,
  up = false,
  children,
}: {
  key: string;
  shown: boolean;
  controls: string;
  up?: boolean;
  children: Snippet;
} = $props();
</script>

<button
  type="button"
  class="toggle"
  aria-expanded={shown}
  aria-controls={controls}
  onclick={() => expanded.set(key, !shown)}
>
  {@render children()}
  <span class={["chevron", { up }]}><Icon name="chevron" size={14} /></span>
</button>

<style>
  .toggle {
    gap: var(--space-2);
    justify-content: flex-start;
    max-width: 100%;
    height: auto;
    min-height: 2rem;
    padding: var(--space-1) var(--space-2);
    margin-left: calc(-1 * var(--space-2));
    border-radius: var(--radius);
    background: none;
    color: var(--text-muted);
    font-weight: var(--fw-label);
    text-align: left;
    white-space: normal;
  }

  .toggle:hover {
    background: var(--surface-2);
    color: var(--text-strong);
  }

  .chevron {
    display: inline-flex;
    transition: transform var(--dur) var(--ease);
  }

  [aria-expanded="true"] .chevron {
    transform: rotate(90deg);
  }

  [aria-expanded="true"] .chevron.up {
    transform: rotate(-90deg);
  }
</style>
