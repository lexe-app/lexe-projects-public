import { openPane, plainClick } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { shownAs } from "./files";

/** Opens the file the person chose, in Files or in the current chat. */
export function openPage(home: string, path: string): void {
  const session = views.session;
  if (session?.kind !== "ready") return;
  openPane({ kind: "page", home, path }, session.account.number);
}

/** Opens an HTML file on a plain click. Modified clicks still follow Files. */
export function viewPage(e: MouseEvent, home: string, path: string): boolean {
  if (shownAs(path)?.kind !== "page" || !plainClick(e)) return false;
  e.preventDefault();
  openPage(home, path);
  return true;
}
