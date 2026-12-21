<script lang="ts">
import type { CostView } from "../../wasm/lexe_bot_wasm.js";

/**
 * What a request cost, as plain lines: the whole, its web searches' part if
 * it made any, and the model's.
 */
let { cost }: { cost: CostView } = $props();

const searches = $derived(
  cost.searches === 1
    ? "1 web search"
    : `${cost.searches.toLocaleString("en")} web searches`,
);
</script>

<div class="cost-lines">
  <p>About {cost.credits}</p>
  {#if cost.searches}<p>{searches}: {cost.search_credits}</p>{/if}
  <p>The model: {cost.model_credits}</p>
</div>

<style>
  .cost-lines {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  p {
    margin: 0;
  }
</style>
