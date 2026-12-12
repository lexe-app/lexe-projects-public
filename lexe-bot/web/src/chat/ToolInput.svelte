<script lang="ts">
import { argText, parseArgs } from "./tool";

/**
 * A tool call's arguments, readably: a command as a shell line, else each
 * argument by name with its text as it is, so that a file keeps its lines,
 * and a list of paths or addresses reads one to a line.
 */
let { input }: { input: string } = $props();

const args = $derived(parseArgs(input));
</script>

{#if !args}
  <pre class="raw"><code>{input}</code></pre>
{:else if typeof args.command === "string" && Object.keys(args).length === 1}
  <pre class="raw"><code
      ><span class="prompt">$</span> {args.command}</code
    ></pre>
{:else}
  <dl class="args">
    {#each Object.entries(args) as [name, value] (name)}
      <dt>{name}</dt>
      <dd class="mono">{argText(value)}</dd>
    {/each}
  </dl>
{/if}

<style>
  .raw {
    margin: 0;
    padding: var(--space-3) var(--space-4);
    font-size: 0.8125rem;
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .raw code {
    font-size: inherit;
  }

  .prompt {
    color: var(--text-muted);
    user-select: none;
  }

  .args {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-2) var(--space-4);
    margin: 0;
    padding: var(--space-3) var(--space-4);
    font-size: 0.8125rem;
  }

  dt {
    color: var(--text-muted);
    font-weight: var(--fw-label);
  }

  dd {
    max-height: 16rem;
    margin: 0;
    overflow-y: auto;
    color: var(--text-strong);
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
