/** Following a link into Settings. */

import { tick } from "svelte";
import { prefersReducedMotion } from "svelte/motion";
import { followLink } from "../lib/router.svelte";
import { type Section, sectionTitle, settingsPath } from "./sections";

/**
 * Follows the link of the click `e` to `section`'s page, calling `onfollow`,
 * and focuses the element `id` there. Without one, it focuses the section's
 * title, with the page at its top.
 */
export async function openSettings(
  e: MouseEvent,
  section: Section,
  { id, onfollow }: { id?: string; onfollow?: () => void } = {},
): Promise<void> {
  if (!followLink(e, settingsPath(section))) return;
  onfollow?.();
  await tick();
  if (id) {
    document.getElementById(id)?.focus();
    return;
  }
  const title = document.getElementById(sectionTitle(section));
  // Only the section that already showed can have scrolled.
  const behavior = prefersReducedMotion.current ? "instant" : "smooth";
  title?.closest(".settings")?.scrollTo({ top: 0, behavior });
  title?.focus({ preventScroll: true });
}
