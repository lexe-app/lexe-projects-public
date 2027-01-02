/**
 * Each chat's unsent message, its text and the files attached to it, kept
 * for the life of the tab so that the chat's composer finds it again. A file
 * uploads as soon as it is attached, and a send carries it once uploaded.
 */

import type { AttachmentView, ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { formatSize } from "../files/files";
import { connected } from "../lib/views.svelte";
import {
  isPicture,
  keepThumbnail,
  pickedThumbnail,
  thumbnail,
} from "./attached";

/** Where a composer's file is. */
export type FileState =
  | { kind: "uploading" }
  /** Uploaded: what a send carries. */
  | { kind: "attached"; attachment: AttachmentView }
  | { kind: "failed"; why: string };

/** A file in a composer. */
export interface ComposerFile {
  /** Its chip's key, unique for the tab's life. */
  id: number;
  name: string;
  /** In bytes. */
  size: number;
  mediaType: string;
  state: FileState;
  /**
   * The file picked, read when its upload starts. None for one that a rewind
   * gave back uploaded.
   */
  file: File | null;
  /**
   * A picture's thumbnail, which is null once made for one that can't be
   * drawn. None for another file.
   */
  thumbnail: Promise<Blob | null> | null;
}

/** A chat's unsent message. */
export class Draft {
  text = $state("");
  /** In the order attached. */
  files = $state<ComposerFile[]>([]);

  /** Nothing typed or attached. */
  get empty(): boolean {
    return !this.text.trim() && !this.files.length;
  }

  /**
   * Send sends only text or a file, once every file is uploaded. So a failed
   * file holds the message until it is removed or uploads on a retry.
   */
  get sendable(): boolean {
    if (this.files.some((file) => file.state.kind !== "attached")) {
      return false;
    }
    return !this.empty;
  }

  /** What a send carries. */
  get attachments(): AttachmentView[] {
    return this.files.flatMap((file) =>
      file.state.kind === "attached"
        ? [$state.snapshot(file.state.attachment)]
        : [],
    );
  }

  /**
   * Attaches each of `picked` that a message can carry, uploading it, and
   * says why each other isn't attached: it is over the limit, or past the
   * most files a message carries.
   */
  async attach(picked: File[]): Promise<string[]> {
    // The client loads the bindings once the page has, and a static import
    // here would put them in the page's first chunk.
    const wasm = await import("../../wasm/lexe_bot_wasm.js");
    const most = wasm.maxAttachments();
    const largest = wasm.maxAttachmentBytes();
    const refused = [];
    for (const file of picked) {
      if (this.files.length >= most) {
        refused.push(
          `A message can have at most ${most} files, so ${file.name} isn't ` +
            "attached.",
        );
      } else if (file.size > largest) {
        refused.push(`${file.name} is over ${formatSize(largest)}.`);
      } else {
        const id = fileId();
        this.files.push({
          id,
          name: file.name,
          size: file.size,
          mediaType: file.type,
          state: { kind: "uploading" },
          file,
          thumbnail: isPicture(file.type) ? pickedThumbnail(file) : null,
        });
        upload(this, id);
      }
    }
    return refused;
  }

  /** Uploads failed file `id` again. */
  retry(id: number): void {
    const shown = this.files.find((file) => file.id === id);
    if (shown?.state.kind !== "failed" || !shown.file) return;
    shown.state = { kind: "uploading" };
    upload(this, id);
  }

  remove(id: number): void {
    this.files = this.files.filter((file) => file.id !== id);
  }

  /** Makes this the message `text` and `attachments`, as a rewind does. */
  fill(text: string, attachments: AttachmentView[]): void {
    this.text = text;
    this.files = attachments.map((attachment) => ({
      id: fileId(),
      name: attachment.name ?? attachment.media_type,
      size: attachment.size,
      mediaType: attachment.media_type,
      state: { kind: "attached", attachment },
      file: null,
      thumbnail: isPicture(attachment.media_type)
        ? thumbnail(attachment).catch(() => null)
        : null,
    }));
  }

  clear(): void {
    this.text = "";
    this.files = [];
  }
}

/** Each chat's draft, by its id, and a new chat's under "". */
const drafts = new Map<string, Draft>();

/** The draft of `chat`, or of a new chat. */
export function draftOf(chat: string | null): Draft {
  const key = chat ?? "";
  let draft = drafts.get(key);
  if (!draft) {
    draft = new Draft();
    drafts.set(key, draft);
  }
  return draft;
}

/**
 * Forgets `chat`'s draft, as the chat was deleted. A composer that still
 * shows it shows it empty, and an upload under way finds its file gone.
 */
export function forgetDraft(chat: string): void {
  drafts.get(chat)?.clear();
  drafts.delete(chat);
}

/** Forgets every draft, a new chat's too, as the account's session ended. */
export function forgetDrafts(): void {
  for (const chat of drafts.keys()) forgetDraft(chat);
}

export function isImage(file: ComposerFile): boolean {
  return file.mediaType.startsWith("image/");
}

let nextId = 0;

/** A chip's key that no other file of the tab has. */
export function fileId(): number {
  return nextId++;
}

/** The last upload asked for, which the next waits for. */
let uploads = Promise.resolve();

/**
 * The core uploads one file at a time, so this uploads `draft`'s file `id`
 * once the files asked for before it have, and holds one file's bytes at a
 * time. A file removed or sent before its turn isn't read. A picture's
 * thumbnail is kept by its hash, for its message to draw.
 */
function upload(draft: Draft, id: number): void {
  uploads = uploads.then(async () => {
    const shown = () => draft.files.find((file) => file.id === id);
    const before = shown();
    if (!before?.file) return;
    const state = await attachFile(before.file);
    const after = shown();
    if (!after) return;
    after.state = state;
    if (state.kind === "attached" && after.thumbnail) {
      keepThumbnail(state.attachment, after.thumbnail);
    }
  });
}

/** Reads `file` and has the core seal and upload it. */
async function attachFile(file: File): Promise<FileState> {
  let data: ArrayBuffer;
  try {
    data = await file.arrayBuffer();
  } catch {
    return { kind: "failed", why: "This file couldn't be read." };
  }
  try {
    const client = await connected();
    const bytes = new Uint8Array(data);
    const attachment = await client.attach(file.name, file.type, bytes);
    return { kind: "attached", attachment };
  } catch (e) {
    return { kind: "failed", why: (e as ErrorView).message };
  }
}
