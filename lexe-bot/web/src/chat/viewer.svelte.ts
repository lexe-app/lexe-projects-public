import { mount, unmount, untrack } from "svelte";
import type { AttachmentView, Block } from "../../wasm/lexe_bot_wasm.js";
import PictureViewer from "./PictureViewer.svelte";

interface Row {
  key: string;
  files: AttachmentView[];
  list: HTMLUListElement;
  /** A thumbnail still loading has no verdict yet. */
  failed: (boolean | undefined)[];
}

interface Viewer {
  blocks: (next: readonly Block[]) => void;
  follow: (row: Row) => void;
  close: () => void;
}

let viewer: Viewer | null = null;

/** Leave the chat without moving focus back into it. */
export function closeViewer(): void {
  viewer?.close();
}

/** Track a pending send even when its row is outside the virtual list. */
export function viewerBlocks(items: readonly Block[]): void {
  viewer?.blocks(items);
}

/** A thumbnail settled or the list mounted a replacement row. */
export function followViewer(row: Row): void {
  viewer?.follow(row);
}

/** The dialog belongs to the chat. Its row may scroll out of the list. */
export function openViewer(row: Row, start: number): void {
  closeViewer();
  const { files, key } = row;
  const messages = row.list.closest<HTMLElement>(
    'section[aria-label="Messages"]',
  );
  let places = $state.raw(files.flatMap((_, i) => (row.failed[i] ? [] : [i])));
  let owner: HTMLUListElement | null = row.list;

  // A user node has no link to its pending request. When the block leaves
  // the chat, keep the gallery open but ignore its outstanding thumbnails.
  function blocks(next: readonly Block[]) {
    if (owner && !next.some((block) => block.key === key)) owner = null;
  }

  function close(last?: number) {
    if (viewer?.close !== close) return;
    viewer = null;
    unmount(view);
    if (last === undefined) return;
    const button = owner?.children[last]?.querySelector("button");
    if (button?.isConnected && !button.disabled) button.focus();
    else messages?.focus();
  }

  function follow(next: Row) {
    if (!owner || next.key !== key) return;
    if (next.list !== owner && !next.list.isConnected) return;
    owner = next.list;
    // On remount, restore a failed thumbnail only once it draws again.
    const known = untrack(() => places);
    const remaining = files.flatMap((_, i) => {
      const failed = next.failed[i] ?? !known.includes(i);
      return failed ? [] : [i];
    });
    if (!remaining.length) close(start);
    else places = remaining;
  }

  const view = mount(PictureViewer, {
    target: document.body,
    props: {
      files,
      get places() {
        return places;
      },
      start,
      onclose: close,
    },
  });
  viewer = { blocks, follow, close };
}
