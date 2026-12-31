/** Links in a chat to files on its home's computer. */

import { parentPath, shownAs } from "../files/files";
import { openLinked } from "../files/openPage";
import { filesPath, followLink } from "../lib/router.svelte";
import type { FileLinks } from "./markdown";

/**
 * Links to the files of `home`, a file in its folder. A plain click opens
 * one in a tab beside the chat; a modified one in Files, which leads back to
 * the in-app path `back`.
 */
export function fileLinks(home: string, back: string): FileLinks {
  const href = (path: string, folder: boolean) =>
    folder ? filesPath(home, path) : filesPath(home, parentPath(path), path);
  return {
    href,
    follow: (e, path, folder) => {
      if (openLinked(e, home, path, folder)) return;
      followLink(e, href(path, folder), back);
    },
    page: (path) => shownAs(path)?.kind === "page",
  };
}
