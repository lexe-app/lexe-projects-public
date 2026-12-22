<script lang="ts">
import type { CostView } from "../../wasm/lexe_bot_wasm.js";

/**
 * What a request cost, split between its web searches and its model, as one
 * line: `150 for 2 web searches, 17 for the model`. Nothing if it made no
 * search, as the model's part is then the whole.
 */
let { cost }: { cost: CostView } = $props();

const searches = $derived(
  cost.searches === 1
    ? "1 web search"
    : `${cost.searches.toLocaleString("en")} web searches`,
);
</script>

{#if cost.searches}
  <p class="cost-split">
    {cost.search_credits} for {searches}, {cost.model_credits} for the model
  </p>
{/if}

<style>
  .cost-split {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
</style>
