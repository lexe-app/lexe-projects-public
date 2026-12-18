/** Saving a chat as a Markdown file. */

import { mount, unmount } from "svelte";
import type { ErrorView, ExportDetail } from "../../wasm/lexe_bot_wasm.js";
import { download } from "../files/download";
import { connected } from "../lib/views.svelte";
import { toast } from "../ui/toast.svelte";
import ExportDialog from "./ExportDialog.svelte";

/**
 * Asks which file to make of chat `chat`, then saves it as a Markdown file,
 * which the core makes from what this device holds, or says why it couldn't.
 */
export async function exportChat(chat: string): Promise<void> {
  const detail = await askDetail();
  if (!detail) return;
  try {
    const { name, text } = (await connected()).exportChat(chat, detail);
    download(name, text);
  } catch (e) {
    toast({ message: (e as ErrorView).message, tone: "error" });
  }
}

/** Shows the dialog that asks which file, and resolves with the answer. */
function askDetail(): Promise<ExportDetail | null> {
  return new Promise((resolve) => {
    const dialog = mount(ExportDialog, {
      target: document.body,
      props: {
        onclose: (detail: ExportDetail | null) => {
          unmount(dialog);
          resolve(detail);
        },
      },
    });
  });
}
