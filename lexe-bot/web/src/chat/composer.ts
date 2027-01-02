/** The composer's keys, its cap and pastes, and the fine print under it. */

import type { SettingsView } from "../../wasm/lexe_bot_wasm.js";
import type { SendWith } from "../lib/device.svelte";

export type KeyLike = Pick<
  KeyboardEvent,
  "key" | "shiftKey" | "metaKey" | "ctrlKey" | "isComposing" | "keyCode"
>;

/**
 * What a key does in the composer: Enter sends and Shift+Enter breaks the
 * line. Where the user chose to send with Cmd+Enter, which Ctrl+Enter is too,
 * Enter alone breaks the line. On a touch screen, whose keyboard has neither
 * Shift+Enter nor Cmd+Enter, Enter breaks the line and the Send button sends.
 * The Enter that ends an input method's composition (`keyCode` 229 in Safari)
 * does neither: it picks the text.
 */
export function composerKey(
  e: KeyLike,
  { sendWith, touch }: { sendWith: SendWith; touch: boolean },
): "send" | "newline" | null {
  if (e.key !== "Enter" || e.isComposing || e.keyCode === 229) return null;
  if (e.shiftKey || touch) return "newline";
  return sendWith === "enter" || e.metaKey || e.ctrlKey ? "send" : "newline";
}

/**
 * The longest message the core sends, in UTF-16 code units, which a
 * string's length counts: a copy of the client's
 * `AccountState::MAX_MESSAGE_UNITS`, for the fields that write a message to
 * check.
 */
export const MAX_MESSAGE = 100_000;

/** Why a field that can't attach a paste as a file refuses a long one. */
export const TOO_LONG =
  "This message is too long. A message can have at most " +
  `${MAX_MESSAGE.toLocaleString("en")} characters.`;

/**
 * The box's placeholder, in a chat or a new one: to the bot named `bot`, or
 * else to lexe.bot.
 */
export function placeholder(inChat: boolean, bot: string | null): string {
  const name = bot ?? "lexe.bot";
  return inChat ? `Reply to ${name}` : `Ask ${name} to do something`;
}

/**
 * Whether pasting `text` over a selection `replaced` units long, in a text
 * `length` units long, would take the text past `MAX_MESSAGE`.
 */
export function pastesPastCap(
  length: number,
  replaced: number,
  text: string,
): boolean {
  return length - replaced + text.length > MAX_MESSAGE;
}

/**
 * The name of a paste attached as a file, beside files named `taken`:
 * "Pasted text.txt", numbered from the second.
 */
export function pastedName(taken: readonly string[]): string {
  let name = "Pasted text.txt";
  for (let n = 2; taken.includes(name); n++) name = `Pasted text ${n}.txt`;
  return name;
}

/**
 * The fine print under the composer: what the agent asks before, with the
 * account's `settings`. Until they are read, it says only that it errs.
 */
export function finePrint(settings: SettingsView | null): string {
  const errs = "lexe.bot can make mistakes";
  if (settings?.mode === "ask") {
    return `${errs}, and asks before it changes things.`;
  }
  if (settings?.send.mode === "ask") {
    return `${errs}, and asks before it sends mail or invites.`;
  }
  return `${errs}.`;
}
