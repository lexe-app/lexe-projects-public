<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import ProductCard from "./ProductCard.svelte";

/** The products the agent showed, in a wrapping row of cards of one size. */
let {
  content,
}: {
  content: Extract<BlockContent, { kind: "products" }>;
} = $props();

/** The most cards drawn, as the core gives. */
const MAX_PRODUCTS = 6;
</script>

<ul class="products" aria-label="Products">
  {#each content.products.slice(0, MAX_PRODUCTS) as product, index (index)}
    <li><ProductCard {product} /></li>
  {/each}
</ul>

<style>
  .products {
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
