<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import PlaceCard from "./PlaceCard.svelte";

/** The places the agent showed, laid out as a row of products is. */
let {
  content,
}: {
  content: Extract<BlockContent, { kind: "places" }>;
} = $props();

/** The most cards drawn, as the core gives. */
const MAX_PLACES = 6;
</script>

<ul class="places" aria-label="Places">
  {#each content.places.slice(0, MAX_PLACES) as place, index (index)}
    <li><PlaceCard {place} /></li>
  {/each}
</ul>

<style>
  .places {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* Two to a row on a phone. */
  @media (max-width: 639px) {
    li {
      width: calc((100% - var(--space-3)) / 2);
    }
  }
</style>
