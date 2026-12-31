<script lang="ts">
import type { CostView } from "../../wasm/lexe_bot_wasm.js";

let { cost }: { cost: CostView } = $props();

const searches = $derived(
  cost.searches === 1
    ? "1 web search"
    : `${cost.searches.toLocaleString("en")} web searches`,
);
</script>

<div class="cost-split">
  <p>About {cost.credits}{cost.searches ? `, including ${searches}` : ""}.</p>
  <p>
    Rereading the chat can cost more when the model can't reuse earlier work.
  </p>
  {#if cost.searches}
    <p>
      {cost.search_credits}
      credits for searches and {cost.model_credits} for the model.
    </p>
  {/if}
</div>

<style>
  .cost-split {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .cost-split p + p {
    margin-top: var(--space-1);
  }
</style>
