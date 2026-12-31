<script lang="ts" module>
import { expanded } from "./expanded.svelte";

const splitKey = (key: string) => `${key}-cost`;

export const splitShown = (key: string) => expanded.get(splitKey(key)) ?? false;
</script>

<script lang="ts">
let { key }: { key: string } = $props();

const shown = $derived(splitShown(key));
</script>

<button
  type="button"
  class="cost"
  aria-expanded={shown}
  onclick={() => expanded.set(splitKey(key), !shown)}
>
  Reply cost
</button>

<style>
  .cost {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    line-height: 1;
    white-space: nowrap;
    height: auto;
    padding: 0;
    border: 0;
    background: none;
    font-weight: inherit;
  }

  .cost:hover {
    background: none;
    color: var(--text-strong);
  }
</style>
