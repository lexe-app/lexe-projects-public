/**
 * The unsent message of an incognito chat, which the client alone holds, in
 * its memory. This shows the client's view of it to the composer and passes on
 * each change, so that the page keeps neither its text nor its images. The
 * client empties it at a send and gives back a message that the home refused.
 */

import type {
  AttachmentView,
  ErrorView,
  IncognitoView,
} from "../../wasm/lexe_bot_wasm.js";
import { formatSize } from "../files/files";
import { connected, dispatch } from "../lib/views.svelte";
import {
  isPicture,
  keepThumbnail,
  pickedThumbnail,
  thumbnail,
} from "./attached";
import { type ComposerFile, fileId } from "./drafts.svelte";

/** The images a picker offers, which are those the client takes. */
export const IMAGE_TYPES = "image/jpeg,image/png,image/gif,image/webp";

export class IncognitoDraft {
  readonly #chat: string;
  #text = $state("");
  /** The images the client holds, in its order. */
  #images = $state<ComposerFile[]>([]);
  /** Those on their way to it. */
  #adding = $state<ComposerFile[]>([]);

  constructor(chat: string, view: IncognitoView) {
    this.#chat = chat;
    this.#text = view.text;
    this.#images = view.images.map(imageFile);
  }

  /**
   * Shows the client's `view` of the draft. The client tells of each write
   * here before the person's next key, so its text is never behind.
   */
  follow(view: IncognitoView): void {
    this.#text = view.text;
    this.#images = view.images.map(
      (image) =>
        this.#images.find((file) => hashOf(file) === image.hash) ??
        imageFile(image),
    );
  }

  get text(): string {
    return this.#text;
  }

  set text(text: string) {
    this.#text = text;
    dispatch({ kind: "set_incognito_draft", chat: this.#chat, text });
  }

  /** In the order attached. */
  get files(): ComposerFile[] {
    return [...this.#images, ...this.#adding];
  }

  /** Nothing typed or attached. */
  get empty(): boolean {
    return !this.text.trim() && !this.files.length;
  }

  /** A send takes text or an image, once the client holds every image. */
  get sendable(): boolean {
    return !this.empty && !this.#adding.length;
  }

  /** Hands each of `picked` to the client, and says why it refused others. */
  async attach(picked: File[]): Promise<string[]> {
    const wasm = await import("../../wasm/lexe_bot_wasm.js");
    const largest = wasm.maxAttachmentBytes();
    const adding = picked.map(pickedFile);
    this.#adding.push(...adding);

    const refused = new Set<string>();
    for (const { id, file, thumbnail } of adding) {
      const why =
        file.size > largest
          ? `${file.name} is over ${formatSize(largest)}.`
          : await this.#add(file, thumbnail);
      if (why) refused.add(why);
      this.#adding = this.#adding.filter((one) => one.id !== id);
    }
    return [...refused];
  }

  /** Hands `file` to the client: why it refused, if it did. */
  async #add(
    file: File,
    made: Promise<Blob | null> | null,
  ): Promise<string | null> {
    let data: ArrayBuffer;
    try {
      data = await file.arrayBuffer();
    } catch {
      return `${file.name} couldn't be read.`;
    }
    try {
      const client = await connected();
      const bytes = new Uint8Array(data);
      const { name, type } = file;
      const image = await client.attachIncognito(this.#chat, name, type, bytes);
      if (made) keepThumbnail(image, made);
      return null;
    } catch (e) {
      return (e as ErrorView).message;
    }
  }

  /** Removes image `id`, unless it is still on its way. */
  remove(id: number): void {
    const file = this.#images.find((file) => file.id === id);
    const image = file && hashOf(file);
    if (!image) return;
    dispatch({ kind: "remove_incognito_image", chat: this.#chat, image });
  }
}

function hashOf({ state }: ComposerFile): string | null {
  return state.kind === "attached" ? state.attachment.hash : null;
}

/** An image that the client holds. */
function imageFile(attachment: AttachmentView): ComposerFile {
  return {
    id: fileId(),
    name: attachment.name ?? attachment.media_type,
    size: attachment.size,
    mediaType: attachment.media_type,
    state: { kind: "attached", attachment },
    file: null,
    thumbnail: thumbnail(attachment).catch(() => null),
  };
}

/** A file just picked. */
function pickedFile(file: File) {
  return {
    id: fileId(),
    name: file.name,
    size: file.size,
    mediaType: file.type,
    state: { kind: "uploading" as const },
    file,
    thumbnail: isPicture(file.type) ? pickedThumbnail(file) : null,
  };
}
