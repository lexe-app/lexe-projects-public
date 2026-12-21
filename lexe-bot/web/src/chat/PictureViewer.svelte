<script lang="ts">
import { flushSync, onMount, untrack } from "svelte";
import type { AttachmentView } from "../../wasm/lexe_bot_wasm.js";
import { download } from "../files/download";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { drawn, picture, pictureName } from "./attached";

/**
 * A message's pictures, one at a time, each downloaded whole as it shows and
 * fitted to the screen on black. The arrow keys, a swipe and the side
 * buttons move among them. A double click or tap, or a pinch, zooms it, and
 * the page under it never zooms. Escape, Close and Back close it, and
 * `onclose` gets the place of the one shown last.
 */
let {
  files,
  places,
  start,
  onclose,
}: {
  files: AttachmentView[];
  /** Original positions of the thumbnails that haven't failed. */
  places: number[];
  /** The place of the picture shown first. */
  start: number;
  onclose: (last: number) => void;
} = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let closeButton: HTMLButtonElement;
let stage: HTMLDivElement;
let img = $state<HTMLImageElement>();
let selected = $state(untrack(() => start));
// If the selected thumbnail itself fails, move to the next or the last.
const at = $derived.by(() => {
  const next = places.findIndex((place) => place >= selected);
  return next < 0 ? places.length - 1 : next;
});
const current = $derived(places[at]);
const name = $derived(pictureName(files[current]));

// Revisiting a picture shares its download only while it is in flight.
const fetching = new Map<number, Promise<Blob>>();
let shown = $state<Blob | null>(null);
let failed = $state(false);
/** The picture's width while zoomed, at most `MAX_ZOOM` times `fitted`. */
let zoom = $state<number | null>(null);
/** The picture's width while fitted, as it was when a zoom began. */
let fitted = 0;
const MAX_ZOOM = 4;

$effect(() => {
  const place = current;
  // A retry must not jump back to a picture we already moved past.
  selected = place;
  zoom = null;
  shown = null;
  failed = false;
  let request = fetching.get(place);
  if (!request) {
    request = untrack(() => picture(files[place])).finally(() => {
      fetching.delete(place);
    });
    fetching.set(place, request);
  }
  let gone = false;
  request.then(
    (blob) => {
      if (!gone) shown = blob;
    },
    () => {
      if (!gone) failed = true;
    },
  );
  return () => {
    gone = true;
  };
});

onMount(() => {
  dialog.showModal();
  closeButton.focus();
});

// A side button may disappear or become disabled after a move or a late
// thumbnail failure. Keep the arrow keys working inside the dialog.
$effect(() => {
  void at;
  void places.length;
  if (dialog.open && !dialog.contains(document.activeElement)) {
    closeButton.focus();
  }
});

function move(by: number) {
  selected = places[Math.min(places.length - 1, Math.max(0, at + by))];
}

/** Zooms the picture to twice its fitted width, or fits it again. */
function ondblclick(e: MouseEvent) {
  const box = img?.getBoundingClientRect();
  if (!box) return;
  if (zoom === null) fitted = box.width;
  const { clientX: x, clientY: y } = e;
  zoomTo(zoom === null ? 2 * fitted : null, spotAt(box, x, y), x, y);
}

/** A point of the picture, as fractions of its width and height. */
type Spot = { across: number; down: number };

/** The point at (`x`, `y`) of the picture laid out in `box`. */
function spotAt(box: DOMRect, x: number, y: number): Spot {
  return {
    across: (x - box.left) / box.width,
    down: (y - box.top) / box.height,
  };
}

/**
 * Zooms the picture to `width`, or to fit if it is null or no wider than
 * fitted, and scrolls its point `spot` to (`x`, `y`).
 */
function zoomTo(width: number | null, spot: Spot, x: number, y: number) {
  if (!img || !fitted) return;
  const wider = width !== null && width > fitted;
  zoom = wider ? Math.min(width, MAX_ZOOM * fitted) : null;
  flushSync();
  const box = img.getBoundingClientRect();
  stage.scrollBy(
    box.left + spot.across * box.width - x,
    box.top + spot.down * box.height - y,
  );
}

function onkeydown(e: KeyboardEvent) {
  if (e.key === "ArrowLeft") move(-1);
  else if (e.key === "ArrowRight") move(1);
  // A browser closes a dialog on Escape by itself, unless it holds back a
  // second Escape that came without a click between.
  else if (e.key === "Escape") dialog.close();
  else return;
  e.preventDefault();
}

/** The pointers down on the stage, by id, where each was last. */
const pointers = new Map<number, { x: number; y: number }>();
/** Where a swipe began, while one pointer is down on a fitted picture. */
let swipe: number | null = null;
/**
 * While two pointers pinch: how far apart they began, the width then, and
 * the point of the picture between them, which stays between them.
 */
let pinch: { apart: number; width: number; spot: Spot } | null = null;

/** How far apart the two pointers down are, and the point between them. */
function spread(): { apart: number; x: number; y: number } {
  const [a, b] = pointers.values();
  const apart = Math.hypot(a.x - b.x, a.y - b.y);
  return { apart, x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
}

function onpointerdown(e: PointerEvent) {
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  swipe = pointers.size === 1 && zoom === null ? e.clientX : null;
  pinch = null;
  if (pointers.size === 2 && img) {
    const box = img.getBoundingClientRect();
    if (zoom === null) fitted = box.width;
    const { apart, x, y } = spread();
    pinch = { apart, width: box.width, spot: spotAt(box, x, y) };
  }
}

function onpointermove(e: PointerEvent) {
  const last = pointers.get(e.pointerId);
  if (!last) return;
  // A mouse let go of off the stage moves on with no button down.
  if (!e.buttons) {
    pointers.delete(e.pointerId);
    return;
  }
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  if (pinch && pointers.size === 2) {
    const { apart, x, y } = spread();
    zoomTo((pinch.width * apart) / pinch.apart, pinch.spot, x, y);
  } else if (zoom !== null && pointers.size === 1) {
    // A zoomed picture pans under a finger, or a mouse held down.
    stage.scrollBy(last.x - e.clientX, last.y - e.clientY);
  }
}

function onpointerup(e: PointerEvent) {
  pointers.delete(e.pointerId);
  pinch = null;
  if (swipe === null) return;
  const dx = e.clientX - swipe;
  swipe = null;
  if (Math.abs(dx) >= 48) move(dx < 0 ? 1 : -1);
}

function onpointercancel(e: PointerEvent) {
  pointers.delete(e.pointerId);
  pinch = null;
  swipe = null;
}
</script>

<svelte:window onpopstate={() => dialog.close()} />

<dialog
  bind:this={dialog}
  class="viewer"
  aria-labelledby="{id}-name"
  onclose={() => onclose(current)}
  {onkeydown}
>
  <header>
    <h2 id="{id}-name">{name}</h2>
    {#if places.length > 1}
      <p class="count">{at + 1} of {places.length}</p>
    {/if}
    <button
      type="button"
      class="ghost icon"
      aria-label="Download {name}"
      title="Download"
      disabled={!shown}
      onclick={() => shown && download(name, shown)}
    >
      <Icon name="download" size={18} />
    </button>
    <button
      bind:this={closeButton}
      type="button"
      class="ghost icon"
      aria-label="Close"
      title="Close"
      onclick={() => dialog.close()}
    >
      <Icon name="x" size={18} />
    </button>
  </header>
  <!-- A swipe moves among the pictures, as the arrow keys and the side
       buttons do, and a pinch zooms, as a double click does. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={stage}
    class="stage"
    class:zoomed={zoom !== null}
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    {onpointercancel}
  >
    {#if failed}
      <p>
        {shown
          ? "This picture can't be shown."
          : "This picture couldn't be downloaded."}
      </p>
    {:else if shown}
      <img
        bind:this={img}
        alt={name}
        draggable="false"
        style:width={zoom === null ? null : `${zoom}px`}
        {ondblclick}
        onerror={() => (failed = true)}
        {@attach drawn(shown)}
      />
    {:else}
      <Spinner size={24} />
      <span class="sr-only">Loading</span>
    {/if}
  </div>
  {#if places.length > 1}
    <button
      type="button"
      class="ghost icon side previous"
      aria-label="Previous picture"
      disabled={at === 0}
      onclick={() => move(-1)}
    >
      <Icon name="chevron-left" size={24} />
    </button>
    <button
      type="button"
      class="ghost icon side next"
      aria-label="Next picture"
      disabled={at === places.length - 1}
      onclick={() => move(1)}
    >
      <Icon name="chevron" size={24} />
    </button>
  {/if}
</dialog>

<style>
  /* The whole screen, dark in either theme, as a photo is best seen. */
  .viewer {
    --bar-height: calc(3.5rem + env(safe-area-inset-top));
    width: 100vw;
    max-width: none;
    height: 100dvh;
    max-height: none;
    margin: 0;
    border: 0;
    border-radius: 0;
    background: #000;
    box-shadow: none;
    color: #f2f2f2;
    /* A pinch anywhere on the viewer is its own, so the page under it never
       zooms. */
    touch-action: none;
  }

  .viewer::backdrop {
    background: transparent;
  }

  header {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    height: var(--bar-height);
    padding: env(safe-area-inset-top) max(var(--space-2), env(safe-area-inset-right))
      0 max(var(--space-4), env(safe-area-inset-left));
  }

  h2 {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: inherit;
    font-size: var(--fs-base);
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    color: #b8b8b8;
    font-size: var(--fs-sm);
    white-space: nowrap;
  }

  .viewer button.ghost {
    color: inherit;
  }

  .viewer button.ghost:hover:not(:disabled) {
    background: rgb(255 255 255 / 0.12);
  }

  .stage {
    position: absolute;
    inset: var(--bar-height) 0 0;
    display: grid;
    place-items: center;
    padding: var(--space-2) var(--space-2)
      max(var(--space-6), env(safe-area-inset-bottom));
    /* A finger's swipe, pinch and pan are the viewer's. A zoomed stage
       scrolls, and a browser would pan a scroller by itself otherwise. */
    touch-action: none;
  }

  .stage:not(.zoomed) {
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
  }

  /* A zoomed picture pans, and `safe` keeps its start in reach. */
  .stage.zoomed {
    overflow: auto;
    place-items: safe center;
  }

  img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    cursor: zoom-in;
    transition-property: none;
    user-select: none;
  }

  .zoomed img {
    max-width: none;
    max-height: none;
    cursor: zoom-out;
  }

  .side {
    position: absolute;
    top: 50%;
    width: 3rem;
    height: 3rem;
    border-radius: 50%;
    transform: translateY(-50%);
  }

  .previous {
    left: var(--space-2);
  }

  .next {
    right: var(--space-2);
  }

  @media (pointer: coarse) {
    .stage:has(~ .side) {
      bottom: calc(3rem + env(safe-area-inset-bottom));
    }

    .side {
      top: auto;
      bottom: max(var(--space-2), env(safe-area-inset-bottom));
      transform: none;
    }

    .previous {
      left: calc(50% - 4rem);
    }

    .next {
      right: calc(50% - 4rem);
    }
  }
</style>
