// An incognito chat's mask, what the mask explains, and its end. Such a chat
// is held in memory alone, so closing the app loses it.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show EndIncognitoIntent;
import 'package:flutter/material.dart';
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        AppAlertDialog,
        DialogWords,
        confirmForGood,
        isDesktop,
        phoneIconTarget;
import 'package:lexe_bot/widget/menu.dart' show MoreMenu, MoreMenuItem;

/// What starts an incognito chat is called.
const newIncognitoChat = "New incognito chat";

/// What ends one is called.
const endIncognitoChat = "End incognito chat";

/// What the mask is called, and the title of what it explains.
const incognitoChat = "Incognito chat";

const _explanation =
    "lexe.bot and your devices do not save this chat. End it or close this "
    "tab, window or app to lose it. The model's host may briefly cache what "
    "it reads to answer faster. On a TEE route this cache is inside the "
    "enclave. Outside a TEE, the host reads what you send and may keep what "
    "its safety checks flag. Actions stay done, including files the agent "
    "writes or mail it sends. Your operating system can make a memory copy "
    "in swap or a crash dump.";

/// An incognito chat's mask, drawn as the web draws it, in the size and the
/// color of the icons around it.
class IncognitoMask extends StatelessWidget {
  const IncognitoMask({super.key, this.size, this.semanticLabel});

  /// None for the size of the icons around it.
  final double? size;

  /// What a screen reader calls it. None where words beside it say so.
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) {
    final theme = IconTheme.of(context);
    final mask = CustomPaint(
      size: Size.square(this.size ?? theme.size!),
      painter: _MaskPainter(theme.color!),
    );
    return switch (this.semanticLabel) {
      null => mask,
      final label => Semantics(label: label, image: true, child: mask),
    };
  }
}

/// Strokes the mask's outline and its two eyes, on a 24-point square.
class _MaskPainter extends CustomPainter {
  _MaskPainter(this.color);

  final Color color;

  static final Path _mask = Path()
    ..moveTo(3, 8.2)
    ..relativeCubicTo(2.8, -1.6, 6, -1.5, 9, 0.1)
    ..relativeCubicTo(3, -1.6, 6.2, -1.7, 9, -0.1)
    ..relativeCubicTo(0.4, 5.2, -1.6, 8.8, -4.9, 8.8)
    ..relativeCubicTo(-2, 0, -2.9, -2.4, -4.1, -2.4)
    ..relativeCubicTo(-1.2, 0, -2.1, 2.4, -4.1, 2.4)
    ..cubicTo(4.6, 17, 2.6, 13.4, 3, 8.2)
    ..close()
    ..moveTo(7, 11.6)
    ..relativeLineTo(2.3, 0)
    ..moveTo(14.7, 11.6)
    ..relativeLineTo(2.3, 0);

  @override
  void paint(Canvas canvas, Size size) {
    canvas
      ..scale(size.width / 24)
      ..drawPath(
        _mask,
        Paint()
          ..color = this.color
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round,
      );
  }

  @override
  bool shouldRepaint(_MaskPainter old) => old.color != this.color;
}

/// What an incognito chat shows before its first message.
class IncognitoWelcome extends StatelessWidget {
  const IncognitoWelcome({super.key});

  @override
  Widget build(BuildContext context) => Center(
    child: SingleChildScrollView(
      padding: const EdgeInsets.all(Space.s500),
      child: Text(
        "lexe.bot and your devices do not save this chat.",
        textAlign: TextAlign.center,
        style: context.fonts.fontUI.copyWith(
          color: LxPalette.of(context).fgSecondary,
          fontSize: Fonts.size300,
          height: 1.4,
        ),
      ),
    ),
  );
}

/// The menu beside "New chat", which offers an incognito chat.
class MoreNewChats extends StatelessWidget {
  const MoreNewChats({super.key, required this.onIncognito});

  final VoidCallback onIncognito;

  @override
  Widget build(BuildContext context) => MoreMenu(
    tooltip: "More ways to start a chat",
    icon: LxIcons.chevronDown,
    style: isDesktop ? null : phoneIconTarget,
    items: [
      MoreMenuItem.drawn(
        const IncognitoMask(),
        newIncognitoChat,
        this.onIncognito,
      ),
    ],
  );
}

/// Explains what is kept of an incognito chat.
Future<void> explainIncognito(BuildContext context) => showDialog(
  context: context,
  builder: (context) => AppAlertDialog(
    title: const Text(incognitoChat),
    content: DialogWords(
      _explanation,
      color: LxPalette.of(context).fgSecondary,
    ),
    actions: [
      TextButton(
        autofocus: true,
        onPressed: Navigator.of(context).pop,
        child: const Text("Close"),
      ),
    ],
  ),
);

/// Asks whether incognito chat `chat` may end, and ends it if so. The
/// question closes by itself if the chat ends first.
Future<void> endIncognito(
  BuildContext context,
  ClientStore store,
  String chat,
) async {
  bool gone() => !store.chats.value.any((listed) => listed.id == chat);
  final confirmed = await confirmForGood(
    context,
    title: "End this incognito chat?",
    body:
        "Its messages and drafts will disappear. Actions the agent already "
        "took stay done.",
    action: "End chat",
    settles: (on: store.chats, answer: () => gone() ? (value: false) : null),
  );
  if (confirmed) store.dispatch(EndIncognitoIntent(chat: chat));
}

/// What closing the app does to the incognito chats, said in its question.
String incognitoLoss(ClientStore store) {
  final several = store.chats.value.where((chat) => chat.incognito).length > 1;
  return "Your incognito ${several ? "chats" : "chat"} will disappear.";
}

/// Asks whether the app may quit, which loses the incognito chats. The
/// question closes by itself if they end first.
Future<bool> confirmIncognitoQuit(BuildContext context, ClientStore store) =>
    confirmForGood(
      context,
      title: "Quit lexe.bot?",
      body: "${incognitoLoss(store)} Actions the agent already took stay done.",
      action: "Quit",
      settles: (
        on: store.chats,
        answer: () => store.hasIncognito ? null : (value: false),
      ),
    );
