/** How a home's files read: their paths, their sizes, and why none show. */

import type {
  CreditsView,
  HomeView,
  ToolStatus,
} from "../../wasm/lexe_bot_wasm.js";
import { parseArgs } from "../chat/tool";
import { when } from "../lib/format";
import { tryingAgain, wakeRefused } from "../main/homes";

/** A part of a folder's path, which goes to that folder. */
export interface Crumb {
  label: string;
  path: string;
}

/**
 * The parts of the folder at `path` on `home`: the agent's working
 * directory, by the home's name, then for an absolute path the root, then
 * each folder down to it. On a computer, the home's name stands for the
 * list of the folders it shares, and `share`, the one that holds `path`, is
 * a part whole.
 */
export function crumbs(
  home: string,
  path: string,
  share: string | null = null,
): Crumb[] {
  const all: Crumb[] = [{ label: home, path: "" }];
  let at = "";
  if (share !== null && (path === share || path.startsWith(`${share}/`))) {
    all.push({ label: share, path: share });
    at = share;
  } else if (path.startsWith("/")) {
    all.push({ label: "/", path: "/" });
    at = "/";
  }
  for (const part of path.slice(at.length).split("/").filter(Boolean)) {
    at = childPath(at, part);
    all.push({ label: part, path: at });
  }
  return all;
}

/**
 * The path `path` on `home` in words, as its crumbs say it: `Cloud › notes
 * › a.md`, and the agent's working directory by the home's name alone.
 */
export function pathWords(home: string, path: string): string {
  return crumbs(home, path)
    .map((crumb) => crumb.label)
    .join(" › ");
}

/** The path of `name`, in the folder at `folder`. */
export function childPath(folder: string, name: string): string {
  if (!folder) return name;
  return folder.endsWith("/") ? `${folder}${name}` : `${folder}/${name}`;
}

/** The path of the folder that holds `path`. */
export function parentPath(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  const at = trimmed.lastIndexOf("/");
  if (at < 0) return "";
  return at === 0 ? "/" : trimmed.slice(0, at);
}

/** The last part of `path`. */
export function baseName(path: string): string {
  return path.replace(/\/+$/, "").split("/").pop() || path;
}

/** How many of a folder's entries a page of its list holds. */
export const PER_PAGE = 100;

/** How many pages `count` entries fill: one, even for none. */
export function pageCount(count: number): number {
  return Math.max(1, Math.ceil(count / PER_PAGE));
}

/** The entries on page `page`, from 1, of `entries`. */
export function pageEntries<T>(entries: T[], page: number): T[] {
  return entries.slice((page - 1) * PER_PAGE, page * PER_PAGE);
}

/**
 * The numbers a pager shows on page `page` of `count`: each, of seven pages
 * or fewer; else the first, the last, and the page with a neighbour each
 * side, a null for each run left out between them, or for a run of one, its
 * number.
 */
export function pagerNumbers(page: number, count: number): (number | null)[] {
  if (count <= 7) return Array.from({ length: count }, (_, i) => i + 1);
  const kept = [...new Set([1, page - 1, page, page + 1, count])].filter(
    (n) => n >= 1 && n <= count,
  );
  return kept.flatMap((n, i) => {
    const skipped = n - (kept[i - 1] ?? 0) - 1;
    if (!skipped) return [n];
    return [skipped === 1 ? n - 1 : null, n];
  });
}

const UNITS = ["KB", "MB", "GB"];

/**
 * `bytes` as `512 bytes`, `1.5 KB` or `33 MB`, in 1,000s, rounded as the app
 * rounds: to a tenth under 10, else whole.
 */
export function formatSize(bytes: number): string {
  if (bytes < 1000) return bytes === 1 ? "1 byte" : `${bytes} bytes`;
  let size = bytes / 1000;
  let unit = 0;
  while (size >= 1000 && unit < UNITS.length - 1) {
    size /= 1000;
    unit += 1;
  }
  return `${size.toFixed(size < 10 ? 1 : 0)} ${UNITS[unit]}`;
}

/**
 * Why `home`'s files can't show now, with the account's `credits`, or null
 * while its session is open, and its files are asked of it.
 */
export function unreachable(
  home: HomeView,
  credits: CreditsView | null,
): string | null {
  const name = home.name;
  const state = home.state;
  switch (state.kind) {
    case "online":
    case "halted":
      return null;
    case "asleep": {
      const why = wakeRefused(home, credits) && credits?.why_out_message;
      return `${name} is asleep. ${why || `Wake ${name} to see the files.`}`;
    }
    case "waking":
      return `${name} is waking. The files show once ${name} is awake.`;
    case "connecting":
      return `Connecting to ${name}…`;
    case "unreachable":
      return tryingAgain(state.error);
    case "offline":
      return `${name} is offline. The files show once ${name} is back online.`;
    case "unpaired":
      return `Pair this device with ${name} to see the files.`;
    case "no_computer":
      return `${name} has no computer, so it has no files.`;
    case "failed":
      return `${name} didn't start. Reason: ${state.error.message}`;
  }
}

/**
 * What a bar over `home`'s folder or file says while it shows as this device
 * has it, which matched what the home had at `matchedAt` (unix ms), with the
 * account's `credits`: why the home can't be asked, as `unreachable` says it
 * but for the files that don't show, then when the copy is from.
 */
export function copyNotice(
  home: HomeView,
  credits: CreditsView | null,
  matchedAt: number,
  now = Date.now(),
): string {
  const copy = `This is your copy from ${when(matchedAt, now)}.`;
  switch (home.state.kind) {
    case "asleep": {
      const why = wakeRefused(home, credits) && credits?.why_out_message;
      return [`${home.name} is asleep.`, why, copy].filter(Boolean).join(" ");
    }
    case "waking":
    case "connecting":
      return copy;
    default: {
      const why = unreachable(home, credits);
      return why ? `${why} ${copy}` : copy;
    }
  }
}

/** The pictures shown in place, by their names' endings, with their types. */
const PICTURES: Record<string, string> = {
  gif: "image/gif",
  jpeg: "image/jpeg",
  jpg: "image/jpeg",
  png: "image/png",
  svg: "image/svg+xml",
  webp: "image/webp",
};

/**
 * How a file named `name` shows here, by its name's ending, and its type:
 * a picture in place, a PDF in the browser's own viewer, a page in the page
 * viewer, or none of these.
 */
export function shownAs(
  name: string,
): { kind: "picture" | "pdf" | "page"; type: string } | null {
  const dot = name.lastIndexOf(".");
  if (dot < 0) return null;
  const ending = name.slice(dot + 1).toLowerCase();
  if (ending === "pdf") return { kind: "pdf", type: "application/pdf" };
  if (ending === "html" || ending === "htm") {
    return { kind: "page", type: "text/html" };
  }
  const picture = PICTURES[ending];
  return picture ? { kind: "picture", type: picture } : null;
}

/** Whether the file `name`, if it is text, is shown as text, to edit. */
export function isEditable(name: string): boolean {
  const kind = shownAs(name)?.kind;
  return kind === undefined || kind === "page";
}

/** Whether the file `name` is a CSV, by its name's ending, as the core reads it. */
export function isCsv(name: string): boolean {
  return name.toLowerCase().endsWith(".csv");
}

/**
 * Why `name` can't be a file's or folder's name in a folder, or null if it
 * can be.
 */
export function badName(name: string): string | null {
  if (name.includes("/")) return "A name can't hold a /.";
  if (name === "." || name === "..") return "That name is taken by the system.";
  return null;
}

/** The tools that write the file their `path` names: the agent's, and the fake's. */
const WRITERS = new Set(["write", "edit", "write_file"]);

/** Every tool whose call can change files on its home. */
const CHANGERS = new Set([
  ...WRITERS,
  "save_attachment",
  "save_cloud_file",
  "shell",
]);

/** Whether a call of the tool `name` can change files on its home. */
export function changesFiles(name: string | null): boolean {
  return CHANGERS.has(name ?? "");
}

/** The file that a finished call wrote, as its `path` says, if it wrote one. */
export function writtenFile(
  name: string | null,
  status: ToolStatus,
  input: string,
): string | null {
  if (status !== "done" || !WRITERS.has(name ?? "")) return null;
  const path = parseArgs(input)?.path;
  return typeof path === "string" && path ? path : null;
}
