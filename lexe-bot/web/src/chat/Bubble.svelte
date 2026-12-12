<script lang="ts">
import { plural } from "../lib/format";
import { expanded } from "./expanded.svelte";
import { fold } from "./fold";

/**
 * A person's message as typed, cut if it is long, with "Show all" under it.
 * A selection stops at the cut; Copy gives all of it.
 */
let {
  key,
  text,
}: {
  /** The block's, which keeps it open as it scrolls out of the list. */
  key: string;
  text: string;
} = $props();

const folded = $derived(fold(text));
const open = $derived(expanded.get(key) ?? false);
</script>

<!-- On one line, as the bubble keeps white space. -->
<div class="bubble">{folded && !open ? folded.shown : text}</div>
{#if folded}
  <button
    type="button"
    class="ghost sm"
    aria-expanded={open}
    onclick={() => expanded.set(key, !open)}
  >
    {open ? "Show less" : `Show all (${plural(folded.lines, "line")})`}
  </button>
{/if}
