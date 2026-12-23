<script lang="ts">
import type { Snippet } from "svelte";
import DisclosureToggle from "./DisclosureToggle.svelte";
import { expanded } from "./expanded.svelte";

/**
 * A summary line that shows or hides `children` below it. Whether it is open
 * is kept by block `key`, so that it survives scrolling out of the list;
 * it is closed until the user opens it.
 */
let {
  key,
  summary,
  children,
}: {
  key: string;
  summary: Snippet;
  children: Snippet;
} = $props();

const id = $props.id();
const shown = $derived(expanded.get(key) ?? false);
</script>

<div class="disclosure">
  <DisclosureToggle {key} {shown} controls={id}>
    {@render summary()}
  </DisclosureToggle>
  {#if shown}
    <div {id} class="body">{@render children()}</div>
  {/if}
</div>

<style>
  .body {
    margin-top: var(--space-2);
  }
</style>
