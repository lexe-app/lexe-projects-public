<script lang="ts">
import type { Snippet } from "svelte";
import Icon from "../ui/Icon.svelte";

/** A choice in a `PickMenu`: a mark while it is the picked one, and its name. */
let {
  name,
  checked,
  disabled = false,
  onpick,
  children,
}: {
  name: string;
  checked: boolean;
  disabled?: boolean;
  onpick: () => void;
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
  <span class="name">{name}</span>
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
</style>
