/** Saving a chat as a Markdown file. */

import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { download } from "../files/download";
import { connected } from "../lib/views.svelte";
import { toast } from "../ui/toast.svelte";

/**
 * Saves chat `chat` as a Markdown file, which the core makes from what this
 * device holds, or says why it couldn't.
 */
export async function exportChat(chat: string): Promise<void> {
  try {
    const { name, text } = (await connected()).exportChat(chat, "normal");
    download(name, text);
  } catch (e) {
    toast({ message: (e as ErrorView).message, tone: "error" });
  }
}
