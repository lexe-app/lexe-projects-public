<script lang="ts">
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { AttachmentView, ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { download } from "../files/download";
import { connected } from "../lib/views.svelte";
import FileChip from "./FileChip.svelte";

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

/** The files downloading, by hash. */
const busy = new SvelteSet<string>();
/** Why each file's last download failed, by hash. */
const failed = new SvelteMap<string, string>();

async function save(file: AttachmentView) {
  if (busy.has(file.hash)) return;
  busy.add(file.hash);
  failed.delete(file.hash);
  try {
    const client = await connected();
    // A copy out of the module's memory, so never a shared buffer.
    const bytes = (await client.download(file.hash)) as Uint8Array<ArrayBuffer>;
    download(file.name ?? "file", bytes);
  } catch (e) {
    failed.set(file.hash, (e as ErrorView).message);
  }
  busy.delete(file.hash);
}
</script>

<ul class="files" style:justify-content="flex-{align}" aria-label="Files">
  {#each files as file}
    <li>
      <FileChip
        name={file.name ?? file.media_type}
        size={file.size}
        busy={busy.has(file.hash) ? "Downloading" : null}
        why={failed.get(file.hash) ?? null}
        onopen={() => save(file)}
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
