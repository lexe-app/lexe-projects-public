<script lang="ts">
import type { Snippet } from "svelte";
import type { Line, Stack } from "../lib/blocks";
import Disclosure from "./Disclosure.svelte";
import { statusText } from "./tool";

/**
 * Calls in a row that did the same thing, closed until the user opens it:
 * how many, what they did, what each did it to, once each, and if they
 * failed, the status a failed call's line shows; then, opened, each line as
 * it shows outside a stack, the thoughts between them too.
 */
let { stack, line }: { stack: Stack; line: Snippet<[Line]> } = $props();

const calls = $derived(
  stack.lines.flatMap(({ block: { content } }) =>
    content.kind === "tool_call" ? [content] : [],
  ),
);
const action = $derived(calls[0].title.action);
const detail = $derived(
  [...new Set(calls.flatMap(({ title }) => title.detail ?? []))].join(", "),
);
/** Their status, if they failed: a stack's calls all failed, or none did. */
const failed = $derived(
  calls[0].status === "failed" ? statusText(calls) : null,
);
/** What a screen reader says of it, as "Asking, 4 times, failed". */
const heard = $derived.by(() => {
  const times = `${action}, ${calls.length} times`;
  return failed ? `${times}, ${failed.toLowerCase()}` : times;
});
</script>

<div class="stack">
  <Disclosure key={stack.key}>
    {#snippet summary()}
      <span class="number" aria-hidden="true">{calls.length}</span>
      <span class="action" aria-hidden="true">{action}</span>
      <!-- Whole, as a browser may put a space where a hidden part starts. -->
      <span class="sr-only">{heard}</span>
      {#if detail}<span class="detail" aria-hidden="true">{detail}</span>{/if}
      {#if failed}<span class="pill" aria-hidden="true">{failed}</span>{/if}
    {/snippet}
    <div class="lines">
      {#each stack.lines as each (each.block.key)}{@render line(each)}{/each}
    </div>
  </Disclosure>
</div>

<style>
  .stack {
    width: 100%;
    max-width: var(--w-chat);
    margin: 0 auto;
    padding: 0 var(--gutter) var(--space-2);
  }

  /* In a call's icon's place, and as wide for a count of one or two
   * digits. */
  .number {
    flex: none;
    min-width: 1.5rem;
    height: 1.25rem;
    padding: 0 0.3rem;
    margin-left: -0.3rem;
    border-radius: var(--radius-sm);
    background: var(--text-2);
    color: var(--bg);
    font-size: var(--fs-xs);
    font-weight: var(--fw-strong);
    font-variant-numeric: tabular-nums;
    line-height: 1.25rem;
    text-align: center;
  }

  /* As a call's line has them. */
  .action {
    flex: none;
    color: var(--text-2);
  }

  :global(.toggle:hover) .action {
    color: var(--text-strong);
  }

  .detail {
    min-width: 0;
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 400;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pill {
    flex: none;
  }

  .lines {
    padding-left: var(--space-4);
    border-left: 2px solid var(--border);
  }

  .lines :global(.block) {
    max-width: none;
    padding-inline: 0;
  }

  .lines :global(.block:last-child) {
    padding-bottom: 0;
  }
</style>
