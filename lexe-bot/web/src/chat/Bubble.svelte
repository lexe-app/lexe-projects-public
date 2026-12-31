<script lang="ts">
import type { Inline } from "../../wasm/lexe_bot_wasm.js";
import { plural } from "../lib/format";
import { expanded } from "./expanded.svelte";
import { fold, foldInlines } from "./fold";
import { renderInlines } from "./markdown";

/**
 * A person's message, its emphasis styled and the rest as typed, cut if it
 * is long, with "Show all" under it. A selection stops at the cut; Copy
 * gives all of it.
 */
let {
  key,
  text,
  inlines,
}: {
  /** The block's, which keeps it open as it scrolls out of the list. */
  key: string;
  /** As typed, which says where it is cut. */
  text: string;
  /** `text` as it shows. */
  inlines: Inline[];
} = $props();

const folded = $derived(fold(text));
const open = $derived(expanded.get(key) ?? false);
const shown = $derived(
  folded && !open ? foldInlines(inlines, folded.shown.length) : inlines,
);
</script>

<div class="bubble" {@attach (element) => renderInlines(element, shown)}></div>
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
