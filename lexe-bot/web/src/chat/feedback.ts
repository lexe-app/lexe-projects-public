/**
 * Sharing feedback: the form that sends Lexe what the person writes, the
 * screenshots they add and the offered chat while its box is checked.
 */

import { mount, unmount } from "svelte";
import type { ChatSummary } from "../../wasm/lexe_bot_wasm.js";
import FeedbackDialog from "./FeedbackDialog.svelte";
import { shortName } from "./fileName";

/** The most screenshots a feedback holds, as `Feedback::MAX_PICTURES`. */
export const MAX_PICTURES = 20;

/**
 * The largest file a screenshot may be, as a sealed feedback's most,
 * `lexe_bot_core::feedback::MAX_SEALED_LEN`: 32 MiB.
 */
export const MAX_PICTURE_BYTES = 32 * 1024 * 1024;

/** The most bytes a feedback's screenshot files take together: 100 MiB. */
export const MAX_TOTAL_BYTES = 100 * 1024 * 1024;

/** The pictures the client reads. */
export const PICTURE_TYPES = [
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
];

/** What the form says, as the app's says too. */
export const FEEDBACK = {
  action: "Share feedback",
  title: "Share feedback",
  label: "Your feedback",
  placeholder:
    "Even if it worked, tell us what felt off or took too many steps.",
  add: "Add screenshots",
  count: (count: number) => `${count} of ${MAX_PICTURES}`,
  screenshot: (place: number) => `Screenshot ${place}`,
  remove: (place: number) => `Remove screenshot ${place}`,
  tooMany: `You can add up to ${MAX_PICTURES} screenshots.`,
  notPicture: "Only PNG, JPEG, GIF and WebP pictures can be added.",
  tooLarge: (name: string) =>
    `${named(name, "A pasted picture")} is too large to add.`,
  tooMuch: (name: string) =>
    `${named(name, "A pasted picture")} would make this too large. Remove a ` +
    "screenshot first.",
  unread: (place: number) =>
    `Couldn't read screenshot ${place}. Remove it and add it again.`,
  include: (title: string) => `Include the chat "${title}"`,
  included:
    "When you send, Lexe's team gets a copy of the current branch of this " +
    "chat as saved on this device. It can include messages, replies, " +
    "model reasoning, saved instructions, and what the agent read and did. " +
    "Uncheck to leave the chat out.",
  foot:
    "Feedback includes your account number and app version. " +
    "Leave sensitive details out of your text and screenshots.",
  cancel: "Cancel",
  send: "Send feedback",
  sending: "Sending",
  sent: "Sent. Thank you.",
} as const;

/**
 * File `name` in quotes, as a chip shows it and without control characters,
 * else `pasted` if that leaves nothing.
 */
function named(name: string, pasted: string): string {
  const shown = shortName(name.replace(/\p{Cc}/gu, "").trim());
  return shown ? `"${shown}"` : pasted;
}

/** A chat the form may offer to include. */
export type OfferedChat = Pick<ChatSummary, "id" | "title" | "held">;

/**
 * Opens the feedback form, which offers to include `chat` if this device
 * holds it.
 */
export function shareFeedback(chat?: OfferedChat | null): void {
  const dialog = mount(FeedbackDialog, {
    target: document.body,
    props: { chat: chat ?? null, onclose: () => unmount(dialog) },
  });
}
