/**
 * The pictures that cards draw, of `show_pictures` and of products, each
 * downloaded once while it is kept, and drawn from memory: never from an
 * address outside.
 */

import type { AttachmentView } from "../../wasm/lexe_bot_wasm.js";
import { connected } from "../lib/views.svelte";

/** The most pictures kept, each at most 1 MiB. */
const MAX_KEPT = 32;

/** The pictures kept, by hash, the one drawn last at the end. */
const kept = new Map<string, Promise<Blob>>();

/**
 * Picture `file` as a Blob of its type, downloaded unless it is kept; it
 * fails for bytes the core's check refuses.
 */
export function pictureBlob(file: AttachmentView): Promise<Blob> {
  const known = kept.get(file.hash);
  if (known) {
    kept.delete(file.hash);
    kept.set(file.hash, known);
    return known;
  }

  const blob = download(file);
  kept.set(file.hash, blob);
  // A failed download is forgotten, so that the card shown again retries.
  blob.catch(() => {
    if (kept.get(file.hash) === blob) kept.delete(file.hash);
  });
  for (const hash of kept.keys()) {
    if (kept.size <= MAX_KEPT) break;
    kept.delete(hash);
  }
  return blob;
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
