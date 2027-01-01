import type {
  SettingsAttentionTarget,
  SettingsItem,
} from "../../wasm/lexe_bot_wasm.js";
import { navigate, plainClick, router } from "../lib/router.svelte";
import { ABOUT_TITLE } from "./about";
import { attentionId, rowId } from "./overview";
import { ADD_EMAIL, type Section, SHARED_LINKS_TITLE } from "./sections";

/** The URL of a detail, optionally opening an editor or focusing a control. */
export function detailPath(id: string, action?: string) {
  const query = new URLSearchParams({ detail: id });
  if (action) query.set("action", action);
  return `/settings?${query}`;
}

/** Where a navigable row leads, including pages outside the overview. */
export function rowPath(item: SettingsItem, bots: boolean) {
  switch (item.kind) {
    case "credits":
      return "/credits";
    case "bots_and_routines":
      return bots ? "/bots" : "/routines";
    case "add_computer":
      return "/add";
    default:
      return detailPath(rowId(item));
  }
}

/** Where a warning leads to fix the issue it describes. */
export function attentionPath(target: SettingsAttentionTarget) {
  return detailPath(
    attentionId(target),
    target.kind === "email" || target.kind === "recovery_code"
      ? "edit"
      : undefined,
  );
}

/** The overview URL that focuses the row or heading with this ID. */
export function focusPath(id: string) {
  return `/settings#${encodeURIComponent(id)}`;
}

/** Opens a detail on a plain click, leaving other link gestures to the browser. */
export function enterDetail(event: MouseEvent, path: string, opener: string) {
  if (!plainClick(event)) return;
  event.preventDefault();
  openPlace(path, opener);
}

/** Marks the current history entry with the opener before pushing the detail. */
export function openPlace(path: string, opener: string) {
  const back = `${router.path}${router.search}#${encodeURIComponent(opener)}`;
  navigate(back, { replace: true });
  navigate(path, { back });
}

/** Accepts Settings URLs with a detail query or opener fragment as return paths. */
export function settingsBack() {
  const back = router.back;
  return back && /^\/settings(?:\/[^/?#]+)?(?:\?|#)/.test(back) ? back : null;
}

/** Follows a plain click on a detail's return link. */
export function leaveDetail(event: MouseEvent, back: string) {
  if (!plainClick(event)) return;
  event.preventDefault();
  returnFromDetail(back);
}

/** Returns to the opener, or replaces the entry after a direct visit. */
export function returnFromDetail(back: string) {
  if (router.back === back) {
    history.back();
  } else {
    navigate(back, { replace: true });
  }
}

/** Maps fragments from the old Settings cards to their new pages or rows. */
export function legacyTarget(id: string): string | null {
  switch (id) {
    case ADD_EMAIL:
      return detailPath("email", ADD_EMAIL);
    case ABOUT_TITLE:
      return detailPath("name");
    case SHARED_LINKS_TITLE:
      return detailPath("shared_links");
    case "model-title":
      return detailPath("model");
    case "effort-title":
      return detailPath("effort");
    case "approvals-title":
      return detailPath("approval");
    case "send-hint":
      return detailPath("sending");
    case "memory-title":
      return detailPath("memory");
    case "privacy-title":
      return detailPath("privacy");
    case "appearance-title":
      return detailPath("appearance");
    case "notifications-title":
      return detailPath("notifications");
    case "kept-files-title":
      return detailPath("copies_of_files");
    case "number-title":
      return focusPath("account_number");
    case "lock-title":
      return focusPath("lock");
    case "email-title":
      return detailPath("email");
    case "password-title":
      return detailPath("password");
    case "recovery-title":
      return detailPath("recovery_code");
    case "away-title":
      return "/routines";
    case "tee-models-only":
      return detailPath("privacy", "tee-models-only");
    case "verification":
    case "verification-title":
      return detailPath("verification");
  }

  const home = /^home-(.+)-title$/.exec(id);
  if (home) return detailPath(`home/${home[1]}`);
  const disk = /^disk-(.+)$/.exec(id);
  if (disk) return detailPath(`home/${disk[1]}`, id);
  const memory = /^memory-(.+)$/.exec(id);
  if (memory) return detailPath("memory", id);
  return null;
}

/** The overview heading that a section link focuses. */
export function sectionAnchor(section: Section) {
  return section === "device" ? "this_device-title" : `${section}-title`;
}

/** Decodes the ID from a URL fragment, or returns an empty string if malformed. */
export function fragmentId(hash: string) {
  try {
    return decodeURIComponent(hash.slice(1));
  } catch {
    return "";
  }
}
