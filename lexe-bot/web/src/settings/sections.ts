import type { HomeView } from "../../wasm/lexe_bot_wasm.js";

/** Section names accepted in saved Settings URLs. */
const SECTIONS = [
  "account",
  "agent",
  "homes",
  "device",
  "verification",
] as const;
export type Section = (typeof SECTIONS)[number];

/** The id of Settings' button that adds an email, which a link focuses. */
export const ADD_EMAIL = "add-email";

export const SHARED_LINKS_TITLE = "shared-links-title";

/** The id of `home`'s name in Settings, for the sidebar's link to it. */
export function homeTitle(home: HomeView): string {
  return `home-${home.id}-title`;
}

/** The path of `section`'s page, or of Settings itself. */
export function settingsPath(section?: Section): string {
  return section ? `/settings/${section}` : "/settings";
}

/** The section whose page is at `path`, if one is. */
export function sectionAt(path: string): Section | undefined {
  return SECTIONS.find((section) => settingsPath(section) === path);
}
