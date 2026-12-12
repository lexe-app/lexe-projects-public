<script lang="ts">
import type { Snippet } from "svelte";
import Icon from "../ui/Icon.svelte";
import { expanded } from "./expanded.svelte";

/**
 * A summary line that shows or hides `children` below it. Whether it is open
 * is kept by block `key`, so that it survives scrolling out of the list;
 * until the user chooses, it is `open`.
 */
let {
  key,
  open = false,
  summary,
  children,
}: {
  key: string;
  open?: boolean;
  summary: Snippet;
  children: Snippet;
} = $props();

const id = $props.id();
const shown = $derived(expanded.get(key) ?? open);
</script>

<div class="disclosure">
  <button
    type="button"
    class="toggle"
    aria-expanded={shown}
    aria-controls={id}
    onclick={() => expanded.set(key, !shown)}
  >
    {@render summary()}
    <span class="chevron"><Icon name="chevron" size={14} /></span>
  </button>
  {#if shown}
    <div {id} class="body">{@render children()}</div>
  {/if}
</div>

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

  .body {
    margin-top: var(--space-2);
  }
</style>
