/**
 * The pictures that messages carry. Each shows as a thumbnail, made small
 * once and kept, and the viewer downloads the whole picture as it opens it.
 * Each is drawn from memory, never from an address outside, and only from
 * bytes that the core's check passes.
 */

import type { Attachment } from "svelte/attachments";
import type { AttachmentView } from "../../wasm/lexe_bot_wasm.js";
import { Kept } from "../lib/kept";
import { connected } from "../lib/views.svelte";

/** The types a message's picture may have. Any other file is a chip. */
const TYPES = new Set([
  "image/apng",
  "image/gif",
  "image/jpeg",
  "image/jpg",
  "image/png",
  "image/webp",
]);

// Target the shorter side for a square crop, subject to the pixel budget.
const SIDE = 240;
// Leave room below 2^20 pixels for rounding either dimension.
const MAX_PIXELS = 1_000_000;

// A browser without canvas resizing may hand back the whole file.
const thumbnails = new Kept<Blob>(64, (blob) => blob.size <= 1 << 20);

/** The core checks the bytes against this particular declaration. */
export function pictureKey(file: AttachmentView): string {
  return `${file.hash}:${file.media_type}`;
}

/** Whether a file of `mediaType` shows as a picture, if its bytes pass. */
export function isPicture(mediaType: string): boolean {
  return TYPES.has(mediaType);
}

/**
 * Picture `file`'s name, or for one without, "picture" and its type's
 * extension, which a download keeps.
 */
export function pictureName(file: AttachmentView): string {
  const type = file.media_type.split("/").pop();
  return file.name ?? `picture.${type === "jpeg" ? "jpg" : type}`;
}

/**
 * The thumbnail of picture `file`, downloaded and made small unless it is
 * kept. It fails for bytes the core's check refuses.
 */
export function thumbnail(file: AttachmentView): Promise<Blob> {
  const { signal } = session;
  const key = pictureKey(file);
  const request = thumbnails.get(key, () =>
    inTurn(async () => {
      const whole = await picture(file, signal);
      const size = await sizeOf(whole);
      if (!size) throw new Error("Not a picture this device draws");
      return shrink(whole, size);
    }),
  );
  rememberBox(key, request);
  return request;
}

// A thumbnail can exceed the blob budget. Keep just its upright dimensions
// across downloads, sharing the measurement with a local pick when available.
type Thumbnail = Promise<Blob | null>;
type Box = { size?: [number, number] };
let boxes = new WeakMap<Thumbnail, Box>();
const sizes = new Map<string, Box>();

// Register at request time. A late load can only update the box it received,
// never put a cleared entry back into the cache.
function rememberBox(key: string, request: Thumbnail, local?: Thumbnail) {
  // A second download can start before the first image fires its load event.
  const box = sizes.get(key) ?? thumbnailBox(request);
  if (local) {
    box.size ??= thumbnailBox(local).size;
    boxes.set(local, box);
  }
  boxes.set(request, box);
  sizes.delete(key);
  sizes.set(key, box);
  for (const oldest of sizes.keys()) {
    if (sizes.size <= 256) break;
    sizes.delete(oldest);
  }
}

export function thumbnailBox(request: Thumbnail): Box {
  let box = boxes.get(request);
  if (!box) {
    box = {};
    boxes.set(request, box);
  }
  return box;
}

export function measured(
  request: Thumbnail,
  img: Element,
): [number, number] | undefined {
  if (!(img instanceof HTMLImageElement)) return;
  const { naturalWidth: w, naturalHeight: h } = img;
  if (!w || !h) return;
  const scale = Math.min(1, SIDE / Math.max(w, h));
  const size: [number, number] = [w * scale, h * scale];
  thumbnailBox(request).size = size;
  return size;
}

/** Let a send use the composer's thumbnail even while it is being made. */
export function keepThumbnail(file: AttachmentView, making: Thumbnail): void {
  const request = making.then((made) => {
    if (!made) throw new Error("No thumbnail");
    return made;
  });
  const key = pictureKey(file);
  rememberBox(key, request, making);
  thumbnails.set(key, request);
}

/** Forgets the thumbnails kept, which may be a deleted chat's. */
export function forgetThumbnails(): void {
  thumbnails.clear();
  sizes.clear();
  boxes = new WeakMap();
}

// A new account must neither fetch the previous account's queued files nor
// wait for its outstanding download. Deleting one chat only clears the cache.
let session = new AbortController();

export function endPictureSession(): void {
  forgetThumbnails();
  session.abort();
  session = new AbortController();
  turn = Promise.resolve();
}

/** Picture `file`, whole. It fails for bytes the core's check refuses. */
export async function picture(
  file: AttachmentView,
  signal = session.signal,
): Promise<Blob> {
  signal.throwIfAborted();
  const client = await connected();
  signal.throwIfAborted();
  // A copy out of the module's memory, so never a shared buffer.
  const bytes = (await client.attachedPicture(file)) as Uint8Array<ArrayBuffer>;
  signal.throwIfAborted();
  return new Blob([bytes], { type: file.media_type });
}

/**
 * The thumbnail of `file`, picked on this device, or null if it can't be
 * read or the core's check refuses it.
 */
export function pickedThumbnail(file: File): Promise<Blob | null> {
  const { signal } = session;
  return inTurn(async () => {
    if (signal.aborted) return null;
    try {
      const size = await sizeOf(file);
      return size && (await shrink(file, size));
    } catch {
      return null;
    }
  });
}

/** The last thumbnail asked to be made, which the next waits for. */
let turn = Promise.resolve();

/**
 * Makes a thumbnail with `make` once the one asked for before it is made, as
 * each holds its picture's bytes, then decodes them.
 */
function inTurn<T>(make: () => Promise<T>): Promise<T> {
  const made = turn.then(make);
  // Free queued files on sign-out even if the current download is stalled.
  const { signal } = session;
  turn = new Promise<void>((resolve) => {
    function release() {
      signal.removeEventListener("abort", release);
      resolve();
    }
    signal.addEventListener("abort", release);
    made.then(release, release);
  });
  return made;
}

/**
 * The width and height, as stored, of `file`, which the core's check reads
 * from its first bytes, or null if the check refuses it.
 */
async function sizeOf(file: Blob): Promise<[number, number] | null> {
  const wasm = await import("../../wasm/lexe_bot_wasm.js");
  const head = file.slice(0, wasm.attachedPictureHead());
  const bytes = new Uint8Array(await head.arrayBuffer());
  const size = wasm.attachedPictureSize(file.type, bytes, BigInt(file.size));
  return size ? [size[0], size[1]] : null;
}

/** Draws `blob` in an `<img>`, revoking its object URL once it goes. */
export function drawn(blob: Blob): Attachment<HTMLImageElement> {
  return (img) => {
    const url = URL.createObjectURL(blob);
    img.src = url;
    return () => URL.revokeObjectURL(url);
  };
}

/** Make a thumbnail upright, preserving the aspect ratio after EXIF rotation. */
async function shrink(
  picture: Blob,
  [width, height]: [number, number],
): Promise<Blob> {
  if (typeof OffscreenCanvas !== "function") return picture;
  const side = SIDE * devicePixelRatio;
  const shorter = Math.min(width, height);
  if (shorter <= side && width * height <= MAX_PIXELS) return picture;

  // The header gives the stored dimensions. The decoder may swap the axes,
  // so bound the width even for the taller orientation (height = width * ratio).
  const ratio = Math.max(width, height) / shorter;
  const resizeWidth = Math.max(
    1,
    Math.floor(Math.min(shorter, side * ratio, Math.sqrt(MAX_PIXELS / ratio))),
  );
  const bitmap = await createImageBitmap(picture, {
    imageOrientation: "from-image",
    resizeWidth,
    resizeQuality: "high",
  });
  try {
    const scale = Math.min(
      1,
      side / Math.min(bitmap.width, bitmap.height),
      Math.sqrt(MAX_PIXELS / (bitmap.width * bitmap.height)),
    );
    const drawnWidth = Math.max(1, Math.round(bitmap.width * scale));
    const drawnHeight = Math.max(1, Math.round(bitmap.height * scale));
    const canvas = new OffscreenCanvas(drawnWidth, drawnHeight);
    const context = canvas.getContext("2d");
    if (!context) return picture;
    context.drawImage(bitmap, 0, 0, drawnWidth, drawnHeight);
    // A JPEG stays one, and any other may be clear in places, as a PNG keeps.
    const jpeg = picture.type === "image/jpeg" || picture.type === "image/jpg";
    const type = jpeg ? "image/jpeg" : "image/png";
    return await canvas.convertToBlob({ type, quality: 0.85 });
  } finally {
    bitmap.close();
  }
}

/** `files` split into the pictures among them and the other files. */
export function byKind(files: AttachmentView[]): {
  pictures: AttachmentView[];
  others: AttachmentView[];
} {
  const pictures = files.filter((file) => isPicture(file.media_type));
  const others = files.filter((file) => !isPicture(file.media_type));
  return { pictures, others };
}
