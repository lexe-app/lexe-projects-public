<script lang="ts">
import { untrack } from "svelte";
import type { AttachmentView } from "../../wasm/lexe_bot_wasm.js";
import { drawn, measured, pictureKey, thumbnailBox } from "./attached";
import FileChip from "./FileChip.svelte";
import { Saves } from "./saves.svelte";

/**
 * A picture a message carries, as a thumbnail that opens the viewer: a plain
 * tile while it downloads, then the picture, in its own shape if `lone`, else
 * cropped to a square. One that can't be drawn, by the core's check or by the
 * browser, is a chip that downloads it, and is `failed`.
 */
let {
  file,
  lone,
  load,
  onopen,
  failed = $bindable(),
}: {
  file: AttachmentView;
  lone: boolean;
  load: () => Promise<Blob>;
  onopen: () => void;
  failed?: boolean;
} = $props();

const name = $derived(file.name ?? file.media_type);
let made = $state.raw<Blob | null>(null);
let request: Promise<Blob>;
let size = $state.raw<[number, number]>();
const saves = new Saves();

// A message gets new views on every update, even for the same file.
const key = $derived(pictureKey(file));
$effect(() => {
  void key;
  made = null;
  failed = undefined;
  let gone = false;
  request = untrack(() => load());
  size = thumbnailBox(request).size;
  request.then(
    (blob) => {
      if (!gone) made = blob;
    },
    () => {
      if (!gone) failed = true;
    },
  );
  return () => {
    gone = true;
  };
});
</script>

{#if failed}
  <FileChip
    {name}
    size={file.size}
    busy={saves.busy.has(file.hash) ? "Downloading" : null}
    why={saves.failed.get(file.hash) ?? null}
    onopen={() => saves.save(file)}
  />
{:else}
  <button
    type="button"
    class={["thumb", lone && "lone"]}
    style:width={lone && size ? `${size[0]}px` : null}
    style:aspect-ratio={lone && size ? `${size[0]} / ${size[1]}` : null}
    aria-label="Picture {name}"
    title={name}
    onclick={onopen}
  >
    {#if made}
      <img
        alt=""
        onload={(e) => {
          size = measured(request, e.currentTarget);
          failed = false;
        }}
        onerror={() => (failed = true)}
        {@attach drawn(made)}
      />
    {/if}
  </button>
{/if}

<style>
  .thumb {
    display: block;
    width: 120px;
    height: 120px;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: var(--radius-xl);
    background: var(--surface-2);
    cursor: zoom-in;
  }

  .thumb img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  /* A remote attachment has no dimensions until its first decode. */
  .lone {
    position: relative;
    width: 240px;
    max-width: 100%;
    height: auto;
    aspect-ratio: 1;
  }

  .lone img {
    position: absolute;
    inset: 0;
    object-fit: contain;
  }
</style>
