/**
 * The pictures that cards draw, of `show_pictures` and of products, each
 * downloaded once while it is kept, and drawn from memory: never from an
 * address outside.
 */

import type { AttachmentView } from "../../wasm/lexe_bot_wasm.js";
import { Kept } from "../lib/kept";
import { connected } from "../lib/views.svelte";

/** The pictures kept, by hash, at most 32 of at most 1 MiB each. */
const kept = new Kept<Blob>(32);

/**
 * Picture `file` as a Blob of its type, downloaded unless it is kept; it
 * fails for bytes the core's check refuses.
 */
export function pictureBlob(file: AttachmentView): Promise<Blob> {
  return kept.get(file.hash, () => download(file));
}

/** Forgets the pictures kept, which may be a deleted chat's. */
export function forgetPictures(): void {
  kept.clear();
}

/**
 * Draws picture `file` from memory: gives `drawn` its object URL once it is
 * downloaded, or calls `failed` if it can't be. The cleanup it returns, for
 * when the picture's box goes, revokes the URL.
 */
export function drawPicture(
  file: AttachmentView,
  drawn: (url: string) => void,
  failed: () => void,
): () => void {
  let made: string | null = null;
  let gone = false;
  pictureBlob(file).then(
    (blob) => {
      if (gone) return;
      made = URL.createObjectURL(blob);
      drawn(made);
    },
    () => {
      if (!gone) failed();
    },
  );
  return () => {
    gone = true;
    if (made) URL.revokeObjectURL(made);
  };
}

async function download(file: AttachmentView): Promise<Blob> {
  const client = await connected();
  // A copy out of the module's memory, so never a shared buffer. The core
  // gives only a JPEG or PNG of the type the file declares.
  const bytes = (await client.picture(file)) as Uint8Array<ArrayBuffer>;
  return new Blob([bytes], { type: file.media_type });
}
