<script lang="ts">
import type { AttachmentView } from "../../wasm/lexe_bot_wasm.js";
import AttachedPicture from "./AttachedPicture.svelte";
import { thumbnail } from "./attached";
import { followViewer, openViewer } from "./viewer.svelte";

/**
 * The pictures a message carries, above its text: a lone one in its own
 * shape, and more as square tiles that wrap. Each opens the viewer, which
 * moves among those not shown as chips.
 */
let {
  files,
  key,
}: {
  files: AttachmentView[];
  key: string;
} = $props();

/** Whether each picture, by its place, is a chip, as it can't be drawn. */
const failed = $state<(boolean | undefined)[]>([]);
let list: HTMLUListElement;

// Keep the actual list even after unmount for any pending rejections.
function rememberList(node: HTMLUListElement) {
  list = node;
}

function snapshot() {
  return { key, files, list, failed: failed.slice() };
}

$effect(() => followViewer(snapshot()));

// A virtualized row can disappear with downloads still pending. Its viewer
// still needs their failures even though there is no chip to draw.
function load(i: number) {
  const row = { key, files };
  const making = thumbnail(files[i]);
  making.catch(() => {
    if (list.isConnected) return;
    const missing: boolean[] = [];
    missing[i] = true;
    followViewer({ ...row, list, failed: missing });
  });
  return making;
}
</script>

<ul {@attach rememberList} class="pictures" aria-label="Pictures">
  {#each files as file, i}
    <li>
      <AttachedPicture
        {file}
        lone={files.length === 1}
        load={() => load(i)}
        onopen={() => openViewer(snapshot(), i)}
        bind:failed={failed[i]}
      />
    </li>
  {/each}
</ul>

<style>
  .pictures li {
    max-width: 100%;
  }

  .pictures {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    justify-content: flex-end;
    max-width: min(100%, calc(3 * 120px + 2 * var(--space-1)));
    margin: 0;
    padding: 0;
    list-style: none;
  }
</style>
