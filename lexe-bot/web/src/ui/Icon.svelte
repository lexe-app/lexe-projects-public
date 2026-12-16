<script lang="ts">
import { type IconName, PATHS } from "./icons";

/**
 * A decorative icon: `<Icon name="copy" />`. Pair it with text, since it's
 * hidden from screen readers.
 */
let {
  name,
  size = 16,
  stroke = 2,
}: { name: IconName; size?: number; stroke?: number } = $props();
</script>

<svg
  aria-hidden="true"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={stroke}
  stroke-linecap="round"
  stroke-linejoin="round"
>
  <!-- Static markup from `PATHS`. -->
  {@html PATHS[name]}
</svg>

<style>
  svg {
    flex: none;
    display: block;
  }
</style>
