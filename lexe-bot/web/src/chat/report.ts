/**
 * Reporting a reply: what its action and dialog say, and the mail the dialog
 * starts. Lexe can't read a chat, so a report holds only what the person
 * writes in it.
 */

/** Where a report goes. */
export const SUPPORT_ADDRESS = "support@lexe.bot";

/** What the reply's action and its dialog say. */
export const REPORT = {
  action: "Report reply",
  title: "Report this reply",
  body:
    "Lexe can't read your chats, so we see a reply only if you send it to " +
    `us. To report one that is harmful or wrong, write to ${SUPPORT_ADDRESS} ` +
    "and include what it said.",
  write: "Write an email",
  copy: "Copy address",
  close: "Close",
} as const;

/**
 * A `mailto:` link that starts a report of a reply by `model`, named as under
 * the reply. It names only the model, so nothing of the chat is in it.
 */
export function reportLink(model: string): string {
  const subject = encodeURIComponent("Report a reply");
  // RFC 6068 asks for CRLF line breaks in a mail's body.
  const body = encodeURIComponent(
    [
      `Model: ${model}`,
      "",
      "What the reply said, and what was wrong with it:",
    ].join("\r\n"),
  );
  return `mailto:${SUPPORT_ADDRESS}?subject=${subject}&body=${body}`;
}
