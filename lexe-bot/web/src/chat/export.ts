/** Saving a chat as a Markdown file. */

import { mount, unmount } from "svelte";
import type { ErrorView, ExportParts } from "../../wasm/lexe_bot_wasm.js";
import { download } from "../files/download";
import { connected } from "../lib/views.svelte";
import { toast } from "../ui/toast.svelte";
import ExportDialog from "./ExportDialog.svelte";

/**
 * Asks what the file of chat `chat` holds, then saves it as a Markdown file,
 * which the core makes from what this device holds, or says why it couldn't.
 */
export async function exportChat(chat: string): Promise<void> {
  const parts = await askParts();
  if (!parts) return;
  try {
    const { name, text } = (await connected()).exportChat(chat, parts);
    download(name, text);
  } catch (e) {
    toast({ message: (e as ErrorView).message, tone: "error" });
  }
}

/** Shows the dialog that asks what the file holds, and resolves with the answer. */
function askParts(): Promise<ExportParts | null> {
  return new Promise((resolve) => {
    const dialog = mount(ExportDialog, {
      target: document.body,
      props: {
        onclose: (parts: ExportParts | null) => {
          unmount(dialog);
          resolve(parts);
        },
      },
    });
  });
}
