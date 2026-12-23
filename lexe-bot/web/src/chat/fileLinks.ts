/** Links in a chat to files on its home's computer. */

import { parentPath, shownAs } from "../files/files";
import { viewPage } from "../files/openPage";
import { filesPath, followLink } from "../lib/router.svelte";
import type { FileLinks } from "./markdown";

/**
 * Links that open in the Files of `home`, a file in its folder, from which
 * Files leads back to the in-app path `back`. A plain click on a page's link
 * opens the page over the chat instead.
 */
export function fileLinks(home: string, back: string): FileLinks {
  const href = (path: string, folder: boolean) =>
    folder ? filesPath(home, path) : filesPath(home, parentPath(path), path);
  return {
    href,
    follow: (e, path, folder) => {
      if (!folder && viewPage(e, home, path)) return;
      followLink(e, href(path, folder), back);
    },
    page: (path) => shownAs(path)?.kind === "page",
  };
}
