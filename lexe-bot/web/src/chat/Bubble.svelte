<script lang="ts">
import type { MdBlock } from "../../wasm/lexe_bot_wasm.js";
import { plural } from "../lib/format";
import { expanded } from "./expanded.svelte";
import { fold, foldBlocks } from "./fold";
import { renderMessage } from "./markdown";

/**
 * A person's message, its quotes, lists and emphasis styled and the rest as
 * typed, cut if it is long, with "Show all" under it. A selection stops at the
 * cut; Copy gives all of it.
 */
let {
  key,
  text,
  blocks,
}: {
  /** The block's, which keeps it open as it scrolls out of the list. */
  key: string;
  /** As typed, which says where it is cut. */
  text: string;
  /** `text` as it shows. */
  blocks: MdBlock[];
} = $props();

const folded = $derived(fold(text));
const open = $derived(expanded.get(key) ?? false);
const shown = $derived(
  folded && !open ? foldBlocks(blocks, text, folded.shown.length) : blocks,
);
</script>

<div class="bubble" {@attach (element) => renderMessage(element, shown)}></div>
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
