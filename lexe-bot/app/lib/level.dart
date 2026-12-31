// A chat's level, which says who besides the person can read the chat: the
// words of its lock and of "Who can read this chat".

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatView,
        DirectEnclaveCheckView,
        DoneModelSelectionOutcome,
        EnclaveCheckView,
        HomeKind,
        HomeView,
        ModelSelectionTarget,
        ModelView,
        PrivacyLevelView,
        VerifiedEnclaveCheckView;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/route/verification.dart' show modelsState;

/// "Who can read this chat": its answer, the lines under it, and whether it
/// links to "Verification", which shows only Cloud's report.
typedef Sheet = ({String answer, List<String> lines, bool verification});

const _enclave = "The model runs in a hardware enclave at Tinfoil.";
const _tools =
    "What the agent's tools read in this chat goes to the same enclave.";

/// Who can read a chat at `level`, as the sheet answers, for a lock's label.
String readers(PrivacyLevelView level) => level == PrivacyLevelView.tee
    ? "Only you"
    : "You, and whoever runs the model";

String modelExposure(PrivacyLevelView? level) => switch (level) {
  PrivacyLevelView.tee => "In a TEE",
  PrivacyLevelView.zdr => "Outside a TEE",
  PrivacyLevelView.unchecked => "Outside a TEE · Unchecked route",
  null => "Exposure unknown",
};

/// The level of a turn with `model` on `home`, in a chat at `chat` if it has
/// a level, as the home would record it: the least private of the three.
/// Null while the home's own is unknown.
PrivacyLevelView? turnLevel(
  ModelView model,
  HomeView? home, {
  PrivacyLevelView? chat,
}) {
  final route = home?.level;
  if (route == null) return null;
  final level = _lessPrivate(route, model.level);
  return chat == null ? level : _lessPrivate(chat, level);
}

/// The less private of `a` and `b`. The levels go from the most private, so
/// the less private is the later.
PrivacyLevelView _lessPrivate(PrivacyLevelView a, PrivacyLevelView b) =>
    a.index > b.index ? a : b;

/// "Who can read this chat" of a chat at `level` on `home`.
Sheet whoCanRead(
  PrivacyLevelView level,
  HomeView? home, {
  ChatView? chat,
  DateTime? now,
}) {
  final name = home?.name ?? "The chat's home";
  final answer = "${readers(level)}.";
  if (level != PrivacyLevelView.tee) {
    final choice = chat?.modelSelection;
    final switched =
        choice != null &&
        choice.outcome is DoneModelSelectionOutcome &&
        choice.target != ModelSelectionTarget.tee;
    if ((chat?.modelChoices.isNotEmpty ?? false) || switched) {
      return (
        answer: switched
            ? "This chat was switched to a model outside a TEE. Messages "
                  "sent since then carry its history there."
            : "This chat is recorded as outside a TEE, "
                  "so its history may have been read there.",
        lines: [
          "That includes attachments, summaries, tool results and any "
              "memories quoted in them.",
          "Switching to a TEE model or relocking can’t undo earlier sharing.",
        ],
        verification: false,
      );
    }
    // An unchecked chat on a home that now checks went unchecked before.
    final sends =
        level != PrivacyLevelView.unchecked ||
        home?.level == PrivacyLevelView.unchecked;
    final went = sends
        ? "$name sends this chat to the model address it was set up with."
        : "Earlier messages in this chat went from "
              "${home?.name ?? "the chat's home"} to the model address it was "
              "set up with.";
    return (
      answer: answer,
      lines: ["$went Nothing was checked there."],
      verification: false,
    );
  }
  final check = home?.enclave;
  final enclave = check is DirectEnclaveCheckView
      ? "The model ran in a hardware enclave at Tinfoil. $name now sends to "
            "its provider directly, so this chat can't go on there. Start a "
            "new chat to go on."
      : "$_enclave $name checks that enclave before sending anything."
            "${_lastChecked(name, check, now)}";
  return (
    answer: answer,
    lines: [enclave, _tools],
    verification: home?.kind == HomeKind.cloud,
  );
}

/// When `name` last checked the models' enclave, or while its checker hasn't
/// verified, the checker's state as "Verification" says it, each after a
/// space. Nothing with no report.
String _lastChecked(String name, EnclaveCheckView? check, DateTime? now) =>
    switch (check) {
      null => "",
      VerifiedEnclaveCheckView(:final report) =>
        " It last checked on "
            "${date_format.formatDayAndTime(report.verifiedAt, now: now)}.",
      _ => " ${modelsState(check, name)!}",
    };
