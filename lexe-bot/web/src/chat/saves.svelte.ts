import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { AttachmentView, ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { download } from "../files/download";
import { connected } from "../lib/views.svelte";

/**
 * Downloads of the files that chips show, each saved as a file and never
 * opened in the page: those under way, and why each last failed, by hash.
 */
export class Saves {
  readonly busy = new SvelteSet<string>();
  readonly failed = new SvelteMap<string, string>();

  async save(file: AttachmentView): Promise<void> {
    if (this.busy.has(file.hash)) return;
    this.busy.add(file.hash);
    this.failed.delete(file.hash);
    try {
      const client = await connected();
      // A copy out of the module's memory, so never a shared buffer.
      const bytes = (await client.download(
        file.hash,
      )) as Uint8Array<ArrayBuffer>;
      download(file.name ?? "file", bytes);
    } catch (e) {
      this.failed.set(file.hash, (e as ErrorView).message);
    }
    this.busy.delete(file.hash);
  }
}
