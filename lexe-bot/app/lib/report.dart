// Reporting a reply: what its action and dialog say, and the mail the dialog
// starts. Lexe can't read a chat, so a report holds only what the person
// writes in it.

/// Where a report goes.
const String supportAddress = "support@lexe.bot";

/// What the reply's action and its dialog say.
const ({
  String action,
  String title,
  String body,
  String write,
  String copy,
  String close,
})
report = (
  action: "Report reply",
  title: "Report this reply",
  body:
      "Lexe can't read your chats, so we see a reply only if you send it to "
      "us. To report one that is harmful or wrong, write to $supportAddress "
      "and include what it said.",
  write: "Write an email",
  copy: "Copy address",
  close: "Close",
);

/// What the dialog says once no app on the device took the mail.
const String noMailApp =
    "No app on this device writes email. Copy the address instead.";

/// A `mailto:` link that starts a report of a reply by `model`, named as under
/// the reply. It names only the model, so nothing of the chat is in it.
String reportLink(String model) {
  // `Uri`'s `queryParameters` would write each space as `+`, which mail apps
  // show.
  final subject = Uri.encodeComponent("Report a reply");
  // RFC 6068 asks for CRLF line breaks in a mail's body.
  final body = Uri.encodeComponent(
    [
      "Model: $model",
      "",
      "What the reply said, and what was wrong with it:",
    ].join("\r\n"),
  );
  return "mailto:$supportAddress?subject=$subject&body=$body";
}
