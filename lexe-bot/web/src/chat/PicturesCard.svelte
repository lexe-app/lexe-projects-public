<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import PictureBox from "./PictureBox.svelte";

/**
 * The pictures the agent showed, in a wrapping row of boxes of one size,
 * each with its caption under it.
 */
let {
  content,
}: {
  content: Extract<BlockContent, { kind: "pictures" }>;
} = $props();
</script>

<ul class="pictures" aria-label="Pictures">
  {#each content.pictures as picture, index (index)}
    <li><PictureBox {picture} n={index + 1} /></li>
  {/each}
</ul>

<style>
  .pictures {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
</style>
