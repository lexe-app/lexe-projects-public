<script lang="ts">
import type { Snippet } from "svelte";
import type { Line, Steps } from "../lib/blocks";
import { plural } from "../lib/format";
import CostSplit from "./CostSplit.svelte";
import Disclosure from "./Disclosure.svelte";
import StackView from "./StackView.svelte";

/**
 * A turn's steps, closed until the user opens it: how many, how many failed,
 * and what the request cost; then, opened, the cost's split if it made web
 * searches, and each row as it shows outside.
 */
let { steps, line }: { steps: Steps; line: Snippet<[Line]> } = $props();

const failed = $derived(steps.failed ? `, ${steps.failed} failed` : "");
const cost = $derived(steps.cost ? ` · about ${steps.cost.credits}` : "");
</script>

<div class="steps">
  <Disclosure key={steps.key}>
    {#snippet summary()}
      {plural(steps.calls, "step")}{failed}{cost}
    {/snippet}
    {#if steps.cost}
      <CostSplit cost={steps.cost} />
    {/if}
    <div class="rows">
      {#each steps.rows as row ("block" in row ? row.block.key : row.key)}
        {#if "block" in row}
          {@render line(row)}
        {:else}
          <StackView stack={row} {line} />
        {/if}
      {/each}
    </div>
  </Disclosure>
</div>

<style>
  .steps {
    width: 100%;
    max-width: var(--w-chat);
    margin: 0 auto;
    padding: 0 var(--gutter) var(--space-2);
  }

  /* Right under the summary's button, whose padding is gap enough, and well
     above the rows, so that the split goes with the summary. */
  .steps :global(.cost-split) {
    margin-top: calc(-1 * var(--space-2));
    margin-bottom: var(--space-4);
  }

  .rows {
    padding-left: var(--space-4);
    border-left: 2px solid var(--border);
  }

  .rows :global(:is(.block, .stack)) {
    max-width: none;
    padding-inline: 0;
  }

  .rows :global(:is(.block, .stack):last-child) {
    padding-bottom: 0;
  }
</style>
