// Reporting a reply: what its action and dialog say. A report sends Lexe the
// reply, its model and what the person writes, as Lexe can't read a chat.

/// What the reply's action and its dialog say.
const ({
  String action,
  String title,
  String body,
  String note,
  String send,
  String cancel,
  String sent,
})
report = (
  action: "Report reply",
  title: "Report this reply",
  body:
      "This sends the reply above to Lexe, with the model's name and "
      "anything you write here. Lexe can't read your chats otherwise.",
  note: "What was wrong (optional)",
  send: "Send report",
  cancel: "Cancel",
  sent: "Report sent. Thank you.",
);
