// A chat's lock, which shows who besides the person can read the chat, and
// "Who can read this chat", which the lock in a chat's header opens.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ChatView, HomeView, PrivacyLevelView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/level.dart' show readers, whoCanRead;
import 'package:lexe_bot/route/settings.dart' show openVerification;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart' show AppAlertDialog;

/// A closed lock for TEE, and an open one for the levels others can read.
IconData levelIcon(PrivacyLevelView level) =>
    level == PrivacyLevelView.tee ? LxIcons.lock : LxIcons.lockOpen;

/// The lock of `level`, at the size and in the colour of the text beside it:
/// `style`, or the text's around it. Unless `labelled` is false, as beside
/// words that say it, a screen reader names who can read it.
class LevelGlyph extends StatelessWidget {
  const LevelGlyph({
    super.key,
    required this.level,
    this.style,
    this.labelled = true,
  });

  final PrivacyLevelView level;
  final TextStyle? style;
  final bool labelled;

  @override
  Widget build(BuildContext context) {
    final style = this.style ?? DefaultTextStyle.of(context).style;
    return Icon(
      levelIcon(this.level),
      size: MediaQuery.textScalerOf(context).scale(style.fontSize ?? 14),
      color: style.color,
      semanticLabel: this.labelled
          ? "Who can read it: ${readers(this.level)}"
          : null,
    );
  }
}

/// Opens "Who can read this chat" of the open chat `chat`, at `level`, whose
/// "What was checked" opens "Verification" in its place.
Future<void> showWhoCanRead(
  BuildContext context,
  ClientStore store,
  ChatView chat,
  PrivacyLevelView level,
) async {
  final verify = await showDialog<bool>(
    context: context,
    builder: (context) => _WhoCanRead(store: store, chat: chat, level: level),
  );
  if (verify == true && context.mounted) {
    await openVerification(context, store);
  }
}

/// The sheet, which follows the chat's level and home as the store has them.
class _WhoCanRead extends StatelessWidget {
  const _WhoCanRead({
    required this.store,
    required this.chat,
    required this.level,
  });

  final ClientStore store;

  /// The chat, and its level, as the sheet opened on them.
  final ChatView chat;
  final PrivacyLevelView level;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([this.store.chat, this.store.homes]),
    builder: (context, _) {
      final open = this.store.chat.value;
      final chat = open != null && open.id == this.chat.id ? open : this.chat;
      return this.dialog(context, chat, this.store.home(chat.home));
    },
  );

  Widget dialog(BuildContext context, ChatView chat, HomeView? home) {
    final p = LxPalette.of(context);
    final level = chat.level ?? this.level;
    final sheet = whoCanRead(level, home, chat: chat);
    final answer = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size400,
      fontVariations: [context.fonts.weightSemiBold],
    );
    final line = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final navigator = Navigator.of(context);
    return AppAlertDialog(
      // The question is quieter than its answer, which the dialog opened for.
      title: Text(
        "Who can read this chat",
        style: context.fonts.fontUI.copyWith(
          color: p.fgSecondary,
          fontSize: Fonts.size200,
          fontVariations: [context.fonts.weightMedium],
        ),
      ),
      content: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 400),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s300,
          children: [
            Row(
              spacing: Space.s200,
              children: [
                LevelGlyph(level: level, style: answer, labelled: false),
                Flexible(child: Text(sheet.answer, style: answer)),
              ],
            ),
            for (final text in sheet.lines) Text(text, style: line),
          ],
        ),
      ),
      actions: [
        if (sheet.verification)
          TextButton(
            onPressed: () => navigator.pop(true),
            child: const Text("What was checked"),
          ),
        TextButton(
          onPressed: () => navigator.pop(false),
          child: const Text("Close"),
        ),
      ],
    );
  }
}
