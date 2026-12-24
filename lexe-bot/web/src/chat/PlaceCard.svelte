<script lang="ts">
import type { PlaceCardView } from "../../wasm/lexe_bot_wasm.js";
import { pageUrl } from "./markdown";
import { drawPicture } from "./pictures";
import { mapUrl, pageHost } from "./places";

/**
 * A place the agent showed: its picture's box, quiet while it downloads and
 * where there is none, then its name, kind, rating, hours, address and
 * note, each as a page said it. Under them, links to the page the values
 * came from, named by its host, and to a map search of the place, each
 * opened as a reply's link is.
 */
let { place }: { place: PlaceCardView } = $props();

/** The object URL drawn, revoked once the card goes. */
let url = $state<string | null>(null);

$effect(() => {
  url = null;
  const file = place.picture;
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

const page = $derived(pageUrl(place.link));
const host = $derived(page && pageHost(page));
const map = $derived(mapUrl(place));

/** A rating's count, as "1,204". */
const count = $derived(place.rating?.count?.toLocaleString("en"));
</script>

<div class="place">
  <span class="box">
    {#if url}<img src={url} alt="" />{/if}
  </span>
  <span class="text">
    <span class="name">{place.name}</span>
    {#if place.kind}<span class="kind">{place.kind}</span>{/if}
    {#if place.rating}
      <span class="rating"
        ><span aria-hidden="true">★</span>
        {place.rating.score}{count ? ` (${count})` : ""} · {place.rating.by}</span
      >
    {/if}
    {#if place.hours}<span class="hours">{place.hours}</span>{/if}
    {#if place.address}<span class="address">{place.address}</span>{/if}
    {#if place.note}<span class="note">{place.note}</span>{/if}
  </span>
  {#if page || map}
    <span class="links">
      {#if page}
        <a
          href={page}
          target="_blank"
          rel="noopener noreferrer nofollow"
          aria-label={`${place.name} on ${host}`}>{host}</a
        >
      {/if}
      {#if map}
        <a
          href={map}
          target="_blank"
          rel="noopener noreferrer nofollow"
          aria-label={`${place.name} on a map`}>Map</a
        >
      {/if}
    </span>
  {/if}
</div>

<style>
  .place {
    display: flex;
    flex-direction: column;
    width: 11rem;
    height: 100%;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  .box {
    display: block;
    aspect-ratio: 1;
    border-bottom: 1px solid var(--border);
    background: var(--chat-fill);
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

  .kind,
  .address {
    color: var(--text-2);
  }

  .rating,
  .hours,
  .note {
    color: var(--text);
  }

  /* At the card's foot, so that a row's links line up. */
  .links {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    margin-top: auto;
    padding: 0 var(--space-3) var(--space-3);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  .links a {
    color: var(--text-2);
  }

  .links a:hover {
    color: var(--text-strong);
  }

  @media (max-width: 639px) {
    .place {
      width: 100%;
    }
  }
</style>
