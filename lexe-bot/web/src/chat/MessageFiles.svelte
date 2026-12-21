<script lang="ts">
import type { AttachmentView } from "../../wasm/lexe_bot_wasm.js";
import FileChip from "./FileChip.svelte";
import { Saves } from "./saves.svelte";

/**
 * The files a message or a tool call carries, as chips that download them:
 * saved, never opened in the page.
 */
let {
  files,
  align = "end",
}: {
  files: AttachmentView[];
  /** The side the chips gather on. */
  align?: "start" | "end";
} = $props();

const saves = new Saves();
</script>

<ul class="files" style:justify-content="flex-{align}" aria-label="Files">
  {#each files as file}
    <li>
      <FileChip
        name={file.name ?? file.media_type}
        size={file.size}
        busy={saves.busy.has(file.hash) ? "Downloading" : null}
        why={saves.failed.get(file.hash) ?? null}
        onopen={() => saves.save(file)}
      />
    </li>
  {/each}
</ul>

<style>
  .files {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
</style>
