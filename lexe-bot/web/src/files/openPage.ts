import { folderPlace, openPane, plainClick } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { chatShown, openTab, type TabContent } from "../main/tabs.svelte";
import { parentPath, shownAs } from "./files";

/**
 * Opens the page that the file at `path` on `home` holds: in a tab beside
 * the chat that shows, else over the page, as from Files.
 */
export function openPage(home: string, path: string): void {
  const chat = chatShown();
  if (chat) {
    void openTab(chat, { kind: "page", home, path });
    return;
  }
  const session = views.session;
  if (session?.kind !== "ready") return;
  openPane({ kind: "page", home, path }, session.account.number);
}

/**
 * Opens the file, or the `folder`, at `path` on `home` that a chat links, on
 * a plain click, in a tab beside the chat: a page as a page, anything else in
 * the file browser. Returns whether it did: a modified click opens Files.
 */
export function openLinked(
  e: MouseEvent,
  home: string,
  path: string,
  folder: boolean,
): boolean {
  const chat = chatShown();
  if (!chat || !plainClick(e)) return false;
  e.preventDefault();
  const page = !folder && shownAs(path)?.kind === "page";
  const place = folder
    ? folderPlace(home, path)
    : folderPlace(home, parentPath(path), path);
  const content: TabContent = page
    ? { kind: "page", home, path }
    : { kind: "files", place };
  void openTab(chat, content);
  return true;
}
