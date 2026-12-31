/** Following a link to a Settings card or control. */

import { tick } from "svelte";
import { prefersReducedMotion } from "svelte/motion";
import { followLink, router } from "../lib/router.svelte";
import { detailPath, legacyTarget } from "./places";
import { type Section, sectionTitle, settingsPath } from "./sections";

/** Resolves a section link or an old control ID to its current Settings URL. */
export function settingsDestination(section: Section, id?: string): string {
  if (id) return legacyTarget(id) ?? settingsPath(section);
  return section === "verification"
    ? detailPath("verification")
    : settingsPath(section);
}

/** Follows a Settings link and calls `onfollow` after client navigation. */
export function openSettings(
  e: MouseEvent,
  section: Section,
  { id, onfollow }: { id?: string; onfollow?: () => void } = {},
): void {
  if (
    followLink(e, settingsDestination(section, id), router.path + router.hash)
  ) {
    onfollow?.();
  }
}

// TODO(ai): Remove once the app shows the Settings overview.
export async function openSection(e: MouseEvent, section: Section) {
  if (!followLink(e, settingsPath(section))) return;
  await tick();
  const title = document.getElementById(sectionTitle(section));
  const behavior = prefersReducedMotion.current ? "instant" : "smooth";
  title?.closest(".settings")?.scrollTo({ top: 0, behavior });
  title?.focus({ preventScroll: true });
}
