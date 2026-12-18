<script lang="ts">
import type { Snippet } from "svelte";
import type { Line, Stack } from "../lib/blocks";
import Icon from "../ui/Icon.svelte";
import Disclosure from "./Disclosure.svelte";
import { statusText, toolIcon } from "./tool";

/**
 * Calls in a row that did the same thing, closed until the user opens it:
 * the first call's icon, what they did, what each did it to, once each, how
 * many times, and if they failed, the status a failed call's line shows;
 * then, opened, each line as it shows outside a stack, the thoughts between
 * them too.
 */
let { stack, line }: { stack: Stack; line: Snippet<[Line]> } = $props();

const calls = $derived(
  stack.lines.flatMap(({ block: { content } }) =>
    content.kind === "tool_call" ? [content] : [],
  ),
);
const action = $derived(calls[0].title.action);
const targets = $derived(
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
      <span class="icon">
        <Icon name={toolIcon(calls[0].name)} size={15} />
      </span>
      <span class="action" aria-hidden="true">{action}</span>
      <!-- Whole, as a browser may put a space where a hidden part starts. -->
      <span class="sr-only">{heard}</span>
      {#if targets}<span class="detail" aria-hidden="true">{targets}</span>{/if}
      <!-- Past what they did it to, which a narrow row clips. -->
      <span class="times" aria-hidden="true">
        {targets && "· "}{calls.length} times
      </span>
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

  /* As a call's line has them. */
  .icon {
    display: inline-flex;
    flex: none;
  }

  .action {
    flex: none;
    color: var(--text-2);
  }

  :global(.toggle:hover) .action {
    color: var(--text-strong);
  }

  .detail,
  .times {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 400;
    white-space: nowrap;
  }

  .detail {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .times,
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
