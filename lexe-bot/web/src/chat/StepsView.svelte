<script lang="ts">
import type { Snippet } from "svelte";
import type { Line, Steps } from "../lib/blocks";
import { plural } from "../lib/format";
import Disclosure from "./Disclosure.svelte";
import StackView from "./StackView.svelte";

/**
 * A finished turn's steps, closed until the user opens it: how many, and how
 * many failed; then, opened, each row as it shows outside.
 */
let { steps, line }: { steps: Steps; line: Snippet<[Line]> } = $props();

const failed = $derived(steps.failed ? `, ${steps.failed} failed` : "");
</script>

<div class="steps">
  <Disclosure key={steps.key}>
    {#snippet summary()}
      {plural(steps.calls, "step")}{failed}
    {/snippet}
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
