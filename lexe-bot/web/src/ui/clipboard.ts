import { toast } from "./toast.svelte";

/** Copies `text`, then says so, or that the browser refused. */
export async function copyWithToast(
  text: string,
  message = "Copied",
): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    toast({ message, tone: "success", timeoutMs: 2000 });
  } catch {
    toast({ message: "Couldn't copy: the browser refused.", tone: "error" });
  }
}
