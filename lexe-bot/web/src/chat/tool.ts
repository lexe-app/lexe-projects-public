/** How a tool call's input and output read in a chat. */

import type {
  BlockContent,
  OutputPart,
  ToolStatus,
  ToolTitle,
} from "../../wasm/lexe_bot_wasm.js";
import { SHARE_DOCUMENT } from "../lib/blocks";
import type { IconName } from "../ui/icons";
import { pageUrl } from "./markdown";

type Call = Extract<BlockContent, { kind: "tool_call" }>;

/** `json` parsed, or null if it isn't JSON. */
function parse(json: string): unknown {
  try {
    return JSON.parse(json);
  } catch {
    return null;
  }
}

/**
 * By the agent's tool names, and the fake's, in the order of the app's
 * `ToolCallCard._icons` in `blocks.dart`.
 */
const ICONS: Record<string, IconName> = {
  shell: "terminal",
  read: "file",
  [SHARE_DOCUMENT]: "link",
  write: "file",
  edit: "file",
  list: "folder",
  search: "search",
  read_file: "file",
  write_file: "file",
  remember: "bookmark",
  edit_memory: "bookmark",
  change_memory: "bookmark",
  bump_memory: "bookmark",
  forget_memory: "bookmark",
  set_about_user: "user",
  web_search: "search",
  read_page: "file",
  browser_open: "file",
  browser_read: "file",
  browser_click: "pointer",
  browser_type: "pencil",
  browser_choose: "pointer",
  browser_key: "keyboard",
  browser_back: "chevron-left",
  browser_upload: "upload",
  browser_tabs: "copy",
  read_skill: "file",
  search_cloud_files: "search",
  list_cloud_folder: "folder",
  read_cloud_file: "file",
  save_cloud_file: "download",
  upload_cloud_file: "upload",
};

/** A call's icon, by its tool's name. */
export function toolIcon(name: string | null): IconName {
  return ICONS[name ?? ""] ?? "zap";
}

/** A call's title on one line: "Running ls". */
export function titleText({ action, detail }: ToolTitle): string {
  return detail ? `${action} ${detail}` : action;
}

/** `value`'s fields by name, or null unless it is a JSON object. */
function record(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** The arguments by name, or null unless `input` is a JSON object. */
export function parseArgs(input: string): Record<string, unknown> | null {
  return record(parse(input));
}

/** Whether `input` has something to show: not blank, nor an empty object. */
export function hasInput(input: string): boolean {
  const args = parseArgs(input);
  return args ? Object.keys(args).length > 0 : input.trim() !== "";
}

/**
 * An argument's value as a card shows it: text as it is, a list of texts
 * one to a line, and anything else as JSON.
 */
export function argText(value: unknown): string {
  if (typeof value === "string") return value;
  if (Array.isArray(value) && value.every((v) => typeof v === "string")) {
    return value.join("\n");
  }
  return JSON.stringify(value);
}

/** `text` on one line, its runs of white space each one space. */
function oneLine(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

/** The tools that change a home's memory. */
export const MEMORY_TOOLS = new Set([
  "remember",
  "edit_memory",
  "change_memory",
  "bump_memory",
  "forget_memory",
]);

/** The tool that changes what the user set about themselves. */
export const ABOUT_TOOL = "set_about_user";

/** The text a tool gave back, its files left out. */
export function outputText(output: readonly OutputPart[]): string {
  return output
    .flatMap((part) => (part.kind === "text" ? [part.text] : []))
    .join("");
}

/** Past this many lines, output is collapsed to its first lines. */
export const SHORT_LINES = 12;

/**
 * Past this many results, a search is collapsed to its first results, about
 * as tall as `SHORT_LINES` lines of output.
 */
export const SHORT_RESULTS = 4;

/** A page a search found, as a person reads it: its title and text as prose. */
type Found = Address & { title: string; text: string | null };

/** A page's address, as a person reads it. */
type Address = {
  url: string;
  /** Where a link to it goes, if one may. */
  href: string | null;
  /** Its host, or else the address. */
  site: string;
};

/**
 * What a finished web call found, as a person reads it: a search's pages, or
 * a page read, with its title if it has one, its text or what the tool said
 * of it, and which of its lines the text holds, as `1-2 of 2`.
 */
export type WebResult =
  | { kind: "search"; found: Found[] }
  | ({
      kind: "page";
      title: string | null;
      text: string;
      lines: string | null;
    } & Address);

/** The tools that look at the web. */
const WEB_TOOLS = new Set(["web_search", "read_page"]);

/**
 * A finished web call's `output`, as a person reads it. Null for any other
 * call, or an output not of the shape `lexebot` writes, which shows as its
 * text.
 */
export function webResult(
  name: string | null,
  status: ToolStatus,
  output: string,
): WebResult | null {
  if (status !== "done" || !WEB_TOOLS.has(name ?? "")) return null;
  const result = record(parse(output));
  if (!result) return null;
  return name === "web_search" ? searchOf(result) : pageOf(result);
}

/**
 * A failed web call's `output`, with the framed server words that `lexebot`
 * ends it with unframed and quoted, as `… said: “…”`. Any other output as
 * it is.
 */
export function failureText(
  name: string | null,
  status: ToolStatus,
  output: string,
): string {
  if (status !== "failed" || !WEB_TOOLS.has(name ?? "")) return output;
  const at = output.indexOf("{");
  const words = at < 0 ? null : unframed(parse(output.slice(at)));
  return words === null ? output : `${output.slice(0, at)}“${words}”`;
}

/**
 * A call's status. A working call's is for screen readers alone, as its title
 * says what the call does, and so is a finished one's, as what went as
 * expected needs no mark.
 */
const STATUS: Record<ToolStatus, string> = {
  writing: "Working",
  waiting: "Waiting for you",
  denied: "Denied",
  running: "Working",
  done: "Done",
  failed: "Failed",
};

/**
 * The status of `calls`, all in the same one, as a call's line says it: the
 * exit status of commands that exited non-zero, if each exited with the
 * same, in place of "Failed".
 */
export function statusText(
  calls: readonly Pick<Call, "status" | "exit_code">[],
): string {
  const [{ status, exit_code: code }, ...rest] = calls;
  const same = rest.every(({ exit_code }) => exit_code === code);
  return code !== null && same ? `Exit ${code}` : STATUS[status];
}

/**
 * Why a failed call failed, on a line, from its `text`; null if it doesn't
 * say. A command's text ends with its status as its last paragraph, which is
 * the line, unless that is the exit status `exitCode` that labels the call;
 * then the line is from what came before.
 */
export function whyFailed(
  name: string | null,
  exitCode: number | null,
  text: string,
): string | null {
  if (name !== "shell") return failureLine(text);
  const end = text.lastIndexOf("\n\n");
  const [before, status] =
    end < 0 ? ["", text] : [text.slice(0, end), text.slice(end + 2)];
  return failureLine(exitCode === null ? status : before);
}

/** The most characters of a failure's line, which a row clips besides. */
const FAILURE_CHARS = 200;

/** A line's start, up to one char past `FAILURE_CHARS`, past blank lines. */
const FAILURE_LINE = new RegExp(`\\S[^\\n]{0,${FAILURE_CHARS}}`, "u");

/**
 * The first line of `text`, a failed call's, that isn't blank, which its row
 * shows beside its title, cut to `FAILURE_CHARS` characters; null if none.
 */
function failureLine(text: string): string | null {
  const line = FAILURE_LINE.exec(text)?.[0].trimEnd();
  if (!line) return null;
  const chars = [...line];
  return chars.length > FAILURE_CHARS
    ? `${chars.slice(0, FAILURE_CHARS - 1).join("")}…`
    : line;
}

/** A search's pages, unless one lacks a title or an address. */
function searchOf({ results }: Record<string, unknown>): WebResult | null {
  if (!Array.isArray(results)) return null;
  const found = results.map(foundOf);
  return found.every((page): page is Found => page !== null)
    ? { kind: "search", found }
    : null;
}

/** A page read, unless it lacks an address. */
function pageOf(page: Record<string, unknown>): WebResult | null {
  const url = outside(page.url);
  if (!url) return null;
  // A page without text says why in words of the tool's own.
  const said = [page.empty, page.unread].find(
    (words): words is string => typeof words === "string",
  );
  return {
    kind: "page",
    title: unframed(page.title),
    text: unframed(page.text) ?? said ?? "",
    lines: typeof page.lines === "string" ? page.lines : null,
    ...address(url),
  };
}

/**
 * Text from outside, such as a page's title, which `lexebot` frames for the
 * model as `{"untrusted": text}`, with a `cut` note if it shortened it.
 */
type Outside = { text: string; cut: boolean };

/** `value`, unless it isn't such a frame. */
function outside(value: unknown): Outside | null {
  const frame = record(value);
  if (typeof frame?.untrusted !== "string") return null;
  return { text: frame.untrusted, cut: typeof frame.cut === "string" };
}

/** `text` as shown: ending in "…" if cut. */
function shown(text: Outside): string {
  return text.cut ? `${text.text}…` : text.text;
}

/** `value`'s text as shown, unless it isn't a frame. */
function unframed(value: unknown): string | null {
  const text = outside(value);
  return text && shown(text);
}

/** A search's result, unless it lacks a title or an address. */
function foundOf(value: unknown): Found | null {
  const result = record(value);
  const title = unframed(result?.title);
  const url = outside(result?.url);
  if (title === null || !url) return null;
  const text = unframed(result?.description);
  return {
    title: unmarked(title),
    text: text && unmarked(text),
    ...address(url),
  };
}

/**
 * `text` as prose, with its markdown's marks dropped and its white space run
 * together. A search result's title and text are cut from pages as markdown.
 * A mark is dropped, never acted on, so no link is made and HTML stays as it
 * is. What may not be a mark stays, as in `#hashtag` and `C#`, and so does a
 * text of marks alone.
 */
export function unmarked(text: string): string {
  let prose = text
    .replace(RULE, "")
    .replace(LINE_MARKS, "")
    .replace(TABLE_ROW, (row) => row.replace(/\|/g, " "));
  // Twice, for marks inside marks, as in `**_both_**` or a linked image.
  for (let i = 0; i < 2; i++) {
    prose = prose.replace(LINK, "$1").replace(EMPHASIS, "$1$3");
  }
  return oneLine(prose.replace(CODE, "$1")) || oneLine(text);
}

/** A line of marks alone: a rule, or the line under a table's head. */
const RULE = /^[ \t]*(?:[-*_=][ \t]*){3,}$|^(?=.*\|)(?=.*-)[ \t|:-]+$/gm;
/** Quote marks at a line's start, then a heading's or a list's. */
const LINE_MARKS = /^[ \t]*(?:>[ \t]?)*(?:#{1,6}(?:[ \t]+|$)|[-*+][ \t]+)?/gm;
/** A table's row, whose pipes go. */
const TABLE_ROW = /^\|.*$/gm;
/** A link, or an image, as `[text](address)` or `![alt](address "title")`. */
const LINK =
  /!?\[([^[\]\n]*)\]\((?:[^()\s]|\([^()\s]*\))*(?:[ \t]+"[^"\n]*")?\)/g;
/**
 * Emphasis marks paired around words, but not inside a word or a file's name,
 * as in `snake_case` or `__init__.py`, nor before a space, as in `2 * 3`, nor
 * against a code mark.
 */
const EMPHASIS =
  /(^|[^\p{L}\p{N}_*`\\])(\*\*|__|\*|_)(\S(?:.*?\S)?)\2(?![\p{L}\p{N}_*`]|\.[\p{L}\p{N}])/gmu;
const CODE = /`([^`\n]+)`/g;

/** `url` as a person reads it. A cut address isn't the page's, so no link. */
function address(url: Outside): Address {
  const host = URL.canParse(url.text) ? new URL(url.text).host : "";
  return {
    url: shown(url),
    href: url.cut ? null : pageUrl(url.text),
    site: host || shown(url),
  };
}
