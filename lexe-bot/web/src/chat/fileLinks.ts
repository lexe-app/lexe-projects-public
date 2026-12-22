/** Links in a chat to files on its home's computer. */

import { parentPath } from "../files/files";
import { filesPath, followLink } from "../lib/router.svelte";
import type { FileLinks } from "./markdown";

/**
 * Links that open in the Files of `home`, a file in its folder, from which
 * Files leads back to the in-app path `back`.
 */
export function fileLinks(home: string, back: string): FileLinks {
  return {
    href: (path, folder) =>
      folder ? filesPath(home, path) : filesPath(home, parentPath(path), path),
    follow: (e, href) => followLink(e, href, back),
  };
}
