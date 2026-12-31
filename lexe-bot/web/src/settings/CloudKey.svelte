<script lang="ts">
import { dispatch, views } from "../lib/views.svelte";
import { depositLines, depositWake } from "./deposit";

/** Shows whether Cloud has the key it needs to run while the user is away. */
const wake = $derived(
  views.settings && depositWake(views.settings, views.homes, views.credits),
);
const lines = $derived(views.settings ? depositLines(views.settings, wake) : []);
let heading = $state<HTMLHeadingElement>();
</script>

{#if lines.length}
  <section class="cloud-key" aria-labelledby="away-title">
    <h2 tabindex="-1" id="away-title" bind:this={heading}>While you're away</h2>
    {#each lines as line (line)}
      <p class="hint">{line}</p>
    {/each}
    {#if wake}
      <button
        type="button"
        class="secondary sm"
        onclick={() => {
          if (wake) dispatch({ kind: "wake", home: wake.home.id });
          heading?.focus();
        }}
      >
        {wake.label}
      </button>
    {/if}
  </section>
{/if}

<style>
  .cloud-key {
    display: grid;
    gap: var(--space-2);
  }

  h2 {
    font-size: var(--fs-sm);
  }

  button {
    justify-self: start;
  }
</style>
