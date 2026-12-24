/**
 * Uploads to and downloads from a home's computer, a piece at a time, each
 * piece a call of the client's: uploads one after another, and downloads
 * one after another, each with its progress and a cancel. They go on
 * whichever page shows, and fail as the home's session ends. What a
 * download read stays in memory until the browser saves it.
 */

import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { connected } from "../lib/views.svelte";
import { download } from "./download";
import { baseName, childPath, formatSize, parentPath } from "./files";

/** The most of a file one call moves: the core's `MAX_FILE_CHUNK_LEN`. */
export const PIECE = 1024 * 1024;
/**
 * The largest file downloaded here, as the page holds a download until the
 * browser saves it.
 */
export const MAX_DOWNLOAD = 1024 ** 3;

/** An upload or a download. */
export type Transfer = {
  id: number;
  home: string;
  /** The file's path on the home. */
  path: string;
  /** The path's last part. */
  name: string;
  /** In bytes. */
  size: number;
  /** The bytes moved so far. */
  done: number;
  state:
    | { kind: "waiting" }
    /** An upload whose name is taken, until the user says to replace. */
    | { kind: "asking" }
    | { kind: "moving" }
    /** A cancel asked while a piece moves, which ends it after. */
    | { kind: "cancelling" }
    | { kind: "failed"; why: string };
} & ({ kind: "upload"; file: File; replace: boolean } | { kind: "download" });

/** The transfers under way, waiting or failed, in the order asked. */
export const transfers = $state<Transfer[]>([]);

/**
 * The folder whose files a change made off its page last changed, counted,
 * for a page that shows it to list it again: an upload's, or an undone
 * delete's.
 */
export const changed = $state({ count: 0, home: "", folder: "" });

/** Says that the files of `folder` on `home` changed. */
export function folderChanged(home: string, folder: string): void {
  changed.count += 1;
  changed.home = home;
  changed.folder = folder;
}

let nextId = 0;

/**
 * Uploads `chosen` into `folder` on `home`, one after another, asking
 * first to replace a file of the same name of those in `taken`, the
 * folder's entries.
 */
export function upload(
  home: string,
  folder: string,
  chosen: File[],
  taken: { name: string; kind: string }[],
): void {
  for (const file of chosen) {
    const { name, size } = file;
    const there = taken.find((entry) => entry.name === name);
    transfers.push({
      id: nextId++,
      kind: "upload",
      file,
      replace: false,
      home,
      path: childPath(folder, name),
      name,
      size,
      done: 0,
      state: !there
        ? { kind: "waiting" }
        : there.kind === "file"
          ? { kind: "asking" }
          : { kind: "failed", why: `${name} is already in this folder.` },
    });
  }
  next("upload");
}

/** Downloads the file at `path` on `home`, of `size` bytes. */
export function startDownload(home: string, path: string, size: number): void {
  const name = baseName(path);
  transfers.push({
    id: nextId++,
    kind: "download",
    home,
    path,
    name,
    size,
    done: 0,
    state:
      size > MAX_DOWNLOAD
        ? { kind: "failed", why: tooLarge(name) }
        : { kind: "waiting" },
  });
  next("download");
}

/** The user said to replace the file an upload's name takes, or not. */
export function answer(id: number, replace: boolean): void {
  const found = find(id);
  if (found?.kind !== "upload" || found.state.kind !== "asking") return;
  if (!replace) {
    drop(id);
    return;
  }
  found.replace = true;
  found.state = { kind: "waiting" };
  next("upload");
}

/**
 * Cancels transfer `id`, at once unless a piece of it moves, after which it
 * ends; a failed one goes.
 */
export function cancel(id: number): void {
  const found = find(id);
  if (found?.state.kind === "moving") found.state = { kind: "cancelling" };
  else if (found && found.state.kind !== "cancelling") drop(id);
}

/** Why `name` isn't downloaded here. */
export function tooLarge(name: string): string {
  return `${name} is over ${formatSize(MAX_DOWNLOAD)}, too large to download here.`;
}

/** A file's size changed as it was read. */
export class Changed extends Error {}

/** A file is over the limit it was read with. */
export class TooLarge extends Error {}

/**
 * The file at `path` on `home`, read by ranges as a blob of `type`, at most
 * `limit` bytes: `progress` hears each range's end and the file's size, and
 * `stopped` is asked after each whether to stop, which gives null. It
 * throws `Changed` if the file's size changes meanwhile, `TooLarge` past
 * the limit, and an `ErrorView` as a call fails.
 */
export async function readFile(
  home: string,
  path: string,
  options: {
    limit: number;
    type?: string;
    progress?: (done: number, size: number) => void;
    stopped?: () => boolean;
  },
): Promise<Blob | null> {
  const client = await connected();
  const parts: Blob[] = [];
  let offset = 0;
  let size: number | null = null;
  do {
    const range = await client.readFileRange(home, path, offset, PIECE);
    if (size !== null && range.size !== size) throw new Changed();
    size = range.size;
    if (size > options.limit) throw new TooLarge();
    // Each range as its own blob, which the browser may keep out of the
    // page's memory.
    parts.push(new Blob([range.data]));
    offset += range.data.length;
    // A range short of the size the file says it has, as one cut meanwhile.
    if (!range.data.length && offset < size) throw new Changed();
    options.progress?.(offset, size);
    if (options.stopped?.()) return null;
  } while (offset < size);
  return new Blob(parts, { type: options.type });
}

/** Starts the next waiting transfer of `kind`, unless one moves. */
function next(kind: Transfer["kind"]): void {
  const ofKind = transfers.filter((t) => t.kind === kind);
  const moving = ofKind.some((t) =>
    ["moving", "cancelling"].includes(t.state.kind),
  );
  const waiting = ofKind.find((t) => t.state.kind === "waiting");
  if (moving || !waiting) return;
  waiting.state = { kind: "moving" };
  const moved = waiting.kind === "upload" ? send(waiting) : receive(waiting);
  moved.finally(() => next(kind));
}

/** Uploads `transfer`'s file. */
async function send(
  transfer: Extract<Transfer, { kind: "upload" }>,
): Promise<void> {
  const { id, home, path, file, replace } = transfer;
  try {
    const whole = await writeBytes(home, path, file, replace, (done) => {
      transfer.done = done;
      return transfer.state.kind !== "cancelling";
    });
    drop(id);
    if (whole) folderChanged(home, parentPath(path));
  } catch (e) {
    fail(transfer, e);
  }
}

/**
 * Writes `data` to the file at `path` on `home`, a piece at a time, over the
 * file that is there if `replace`. After each piece, `wrote` hears how much
 * the home has, and stops the write there by answering false, unless that
 * piece was the last. Gives whether all was written. A home that has
 * gathered part of it is told to drop that, where the write stops or fails.
 */
export async function writeBytes(
  home: string,
  path: string,
  data: Blob,
  replace: boolean,
  wrote: (done: number) => boolean = () => true,
): Promise<boolean> {
  const client = await connected();
  let upload: string | null = null;
  let done = 0;
  try {
    do {
      const end = Math.min(done + PIECE, data.size);
      const piece = new Uint8Array(await data.slice(done, end).arrayBuffer());
      const last = end === data.size;
      const written = await client.writeFile(
        home,
        path,
        upload,
        done,
        piece,
        last,
        replace,
      );
      upload = written.upload;
      done = written.taken;
      if (!wrote(done) && !last) {
        client.cancelUpload(home, upload);
        return false;
      }
    } while (done < data.size);
    return true;
  } catch (e) {
    // A piece that failed on this side, unanswered or cut off, may have
    // reached the home, which then keeps what it gathered until the upload
    // idles out, unless told now.
    if (upload) client.cancelUpload(home, upload);
    throw e;
  }
}

/** Downloads `transfer`'s file, a range at a time, then saves it. */
async function receive(transfer: Transfer): Promise<void> {
  const { id, home, path, name } = transfer;
  try {
    const blob = await readFile(home, path, {
      limit: MAX_DOWNLOAD,
      progress: (done, size) => {
        transfer.done = done;
        transfer.size = size;
      },
      stopped: () => transfer.state.kind === "cancelling",
    });
    if (blob) download(name, blob);
    drop(id);
  } catch (e) {
    fail(transfer, e);
  }
}

/** `transfer` failed with `e`, which says why, unless it was cancelled. */
function fail(transfer: Transfer, e: unknown): void {
  if (transfer.state.kind === "cancelling") {
    drop(transfer.id);
    return;
  }
  const name = transfer.name;
  const why =
    e instanceof Changed
      ? `${name} changed while it was downloading.`
      : e instanceof TooLarge
        ? tooLarge(name)
        : (e as ErrorView).message;
  transfer.state = { kind: "failed", why };
}

function find(id: number): Transfer | undefined {
  return transfers.find((t) => t.id === id);
}

/** Forgets transfer `id`. */
function drop(id: number): void {
  const at = transfers.findIndex((t) => t.id === id);
  if (at >= 0) transfers.splice(at, 1);
}
