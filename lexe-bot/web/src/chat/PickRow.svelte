<script lang="ts">
import type { Snippet } from "svelte";
import Icon from "../ui/Icon.svelte";

/** A choice in a `PickMenu`: a mark while it is the picked one, and its name. */
let {
  name,
  checked,
  disabled = false,
  onpick,
  detail,
  children,
}: {
  name: string;
  checked: boolean;
  disabled?: boolean;
  onpick: () => void;
  detail?: Snippet;
  /** What follows the name. */
  children?: Snippet;
} = $props();
</script>

<button
  type="button"
  role="menuitemradio"
  aria-checked={checked}
  {disabled}
  onclick={onpick}
>
  <Icon name="check" size={16} />
  {#if detail}
    <span class="description">
      <span class="name">{name}</span>
      {@render detail()}
    </span>
  {:else}
    <span class="name">{name}</span>
  {/if}
  {@render children?.()}
</button>

<style>
  [aria-checked="false"] > :global(svg) {
    visibility: hidden;
  }

  .name {
    min-width: 0;
    line-height: 1.25;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .description {
    display: grid;
    gap: var(--space-1);
    min-width: 0;
  }
</style>
