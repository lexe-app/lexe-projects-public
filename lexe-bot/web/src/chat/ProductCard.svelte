<script lang="ts">
import type { ProductView } from "../../wasm/lexe_bot_wasm.js";
import { pageUrl } from "./markdown";
import { drawPicture } from "./pictures";

/**
 * A product the agent showed: its picture's box, quiet while it downloads
 * and where there is none, then its name, price, shop and note. The card
 * is one link to its page, opened as a reply's link is, named by its name,
 * price and shop.
 */
let { product }: { product: ProductView } = $props();

/** The object URL drawn, revoked once the card goes. */
let url = $state<string | null>(null);

$effect(() => {
  url = null;
  const file = product.picture;
  if (!file) return;
  // One that can't be drawn keeps the quiet box.
  return drawPicture(
    file,
    (made) => {
      url = made;
    },
    () => {},
  );
});

const href = $derived(pageUrl(product.link));
const name = $derived(
  [product.name, product.price, product.shop].filter(Boolean).join(", "),
);
</script>

{#snippet card()}
  <span class="box">
    {#if url}<img src={url} alt="" />{/if}
  </span>
  <span class="text">
    <span class="name">{product.name}</span>
    {#if product.price}<span class="price">{product.price}</span>{/if}
    {#if product.shop}<span class="shop">{product.shop}</span>{/if}
    {#if product.note}<span class="note">{product.note}</span>{/if}
  </span>
{/snippet}

{#if href}
  <a
    class="product"
    {href}
    target="_blank"
    rel="noopener noreferrer nofollow"
    aria-label={name}
  >
    {@render card()}
  </a>
{:else}
  <div class="product">{@render card()}</div>
{/if}

<style>
  .product {
    display: flex;
    flex-direction: column;
    width: 11rem;
    height: 100%;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    color: inherit;
    text-decoration: none;
  }

  .box {
    display: block;
    aspect-ratio: 1;
    border-bottom: 1px solid var(--border);
    background: var(--surface-2);
  }

  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-3);
    font-size: var(--fs-sm);
    line-height: 1.35;
    overflow-wrap: anywhere;
  }

  .name {
    display: -webkit-box;
    overflow: hidden;
    color: var(--text-strong);
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .price {
    color: var(--text-strong);
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .shop {
    color: var(--text-2);
  }

  .note {
    color: var(--text);
  }

  a.product:hover .name {
    text-decoration: underline;
  }

  @media (max-width: 639px) {
    .product {
      width: 100%;
    }
  }
</style>
