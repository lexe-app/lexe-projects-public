<script lang="ts">
import type { PictureView } from "../../wasm/lexe_bot_wasm.js";
import { pageUrl } from "./markdown";
import { drawPicture } from "./pictures";

/**
 * A picture the agent showed: a quiet box while it downloads, then the
 * picture, kept to its shape; its caption alone if it can't be drawn. One
 * with a link opens it as a reply's link does.
 */
let { picture, n }: { picture: PictureView; n: number } = $props();

/** The object URL drawn, revoked once the box goes. */
let url = $state<string | null>(null);
let failed = $state(false);

$effect(() => {
  url = null;
  failed = false;
  return drawPicture(
    picture.file,
    (made) => {
      url = made;
    },
    () => {
      failed = true;
    },
  );
});

const href = $derived(picture.link ? pageUrl(picture.link) : null);
const alt = $derived(picture.caption ?? `Picture ${n}`);
</script>

{#snippet drawn()}
  {#if !failed}
    <span class="box">
      {#if url}
        <img src={url} {alt} />
      {:else}
        <span class="loading" role="img" aria-label={alt}></span>
      {/if}
    </span>
  {/if}
  <!-- The box says the caption already, unless it failed. -->
  {#if picture.caption}
    <span class="caption" aria-hidden={!failed}>{picture.caption}</span>
  {/if}
{/snippet}

{#if href}
  <a class="picture" {href} target="_blank" rel="noopener noreferrer nofollow">
    {@render drawn()}
  </a>
{:else}
  <figure class="picture">{@render drawn()}</figure>
{/if}

<style>
  .picture {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    width: 10rem;
    margin: 0;
    color: inherit;
    text-decoration: none;
  }

  .box {
    display: block;
    width: 10rem;
    height: 10rem;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--chat-fill);
  }

  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .loading {
    display: block;
    width: 100%;
    height: 100%;
  }

  .caption {
    color: var(--text-2);
    font-size: var(--fs-sm);
    line-height: 1.35;
    overflow-wrap: anywhere;
  }

  a.picture:hover .caption {
    text-decoration: underline;
  }
</style>
