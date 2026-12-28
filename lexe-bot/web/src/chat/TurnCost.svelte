<script lang="ts" module>
import { expanded } from "./expanded.svelte";

const splitKey = (key: string) => `${key}-cost`;

/** Whether the cost that block `key` shows is open to its split. */
export const splitShown = (key: string) => expanded.get(splitKey(key)) ?? false;
</script>

<script lang="ts">
import type { CostView } from "../../wasm/lexe_bot_wasm.js";

/**
 * What a turn's request cost, as `about 17 credits`. If it made web searches, a
 * press opens or closes its split, which the block that holds this shows as
 * `splitShown` says.
 */
let {
  key,
  cost,
}: {
  /** The block's. */
  key: string;
  cost: CostView;
} = $props();

const shown = $derived(splitShown(key));
</script>

{#if cost.searches}
  <button
    type="button"
    class="cost"
    aria-expanded={shown}
    onclick={() => expanded.set(splitKey(key), !shown)}
  >
    about {cost.credits}
  </button>
{:else}
  <span class="cost">about {cost.credits}</span>
{/if}

<style>
  .cost {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    line-height: 1;
    white-space: nowrap;
  }

  button.cost {
    height: auto;
    padding: 0;
    border: 0;
    background: none;
    font-weight: inherit;
  }

  button.cost:hover {
    background: none;
    color: var(--text-strong);
  }
</style>
