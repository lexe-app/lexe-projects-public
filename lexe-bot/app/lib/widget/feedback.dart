// Sharing feedback: the form that sends Lexe what the person writes, the
// screenshots they add and the offered chat while its box is checked.

import 'dart:async' show unawaited;
import 'dart:typed_data' show Uint8List;

import 'package:file_selector/file_selector.dart'
    show XFile, XTypeGroup, openFiles;
import 'package:flutter/material.dart';
import 'package:lexe_bot/store.dart' show SendFeedback;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        AppAlertDialog,
        ErrorLine,
        Spinner,
        WholeWords,
        WordedField,
        announce,
        isDesktop;
import 'package:lexe_bot/widget/notices.dart' show noticeSender;
import 'package:mime/mime.dart' show lookupMimeType;

/// The most screenshots a feedback holds, as the core's limit.
const maxPictures = 20;

/// The largest file a screenshot may be: a sealed feedback's most,
/// `lexe_bot_core::feedback::MAX_SEALED_LEN`, 32 MiB.
const maxPictureBytes = 32 * 1024 * 1024;

/// The most bytes a feedback's screenshot files take together: 100 MiB.
const maxTotalBytes = 100 * 1024 * 1024;

/// What the form, and the actions that open it, say.
final feedback = (
  action: "Share feedback",
  title: "Share feedback",
  label: "Your feedback",
  placeholder:
      "Even if it worked, tell us what felt off or took too many steps.",
  add: "Add screenshots",
  count: (int n) => "$n of $maxPictures",
  screenshot: (int place) => "Screenshot $place",
  remove: (int place) => "Remove screenshot $place",
  tooMany: "You can add up to $maxPictures screenshots.",
  notPicture: "Only PNG, JPEG, GIF and WebP pictures can be added.",
  tooLarge: (String name) =>
      "${_named(name, "A pasted picture")} is too large to add.",
  tooMuch: (String name) =>
      "${_named(name, "A pasted picture")} would make this too large. "
      "Remove a screenshot first.",
  unread: (String name) => "Couldn't read ${_named(name, "a pasted picture")}.",
  include: (String title) => 'Include the chat "$title"',
  included:
      "When you send, Lexe's team gets a copy of the current branch of this "
      "chat as saved on this device. It can include messages, replies, "
      "model reasoning, saved instructions, and what the agent read and did. "
      "Uncheck to leave the chat out.",
  foot:
      "Feedback includes your account number and app version. "
      "Leave sensitive details out of your text and screenshots.",
  cancel: "Cancel",
  send: "Send feedback",
  sending: "Sending",
  sent: "Sent. Thank you.",
  // As the client's own, should the call itself fail.
  notSent: "Couldn't send. Nothing was lost; try again.",
);

/// File `name` in quotes, without control characters and cut in the middle
/// if long, as the web's chips cut it, else `pasted` if that leaves nothing.
String _named(String name, String pasted) {
  const longest = 28;
  final chars = name
      .replaceAll(RegExp(r"\p{Cc}", unicode: true), "")
      .trim()
      .runes
      .toList();
  if (chars.isEmpty) return pasted;
  if (chars.length <= longest) return '"${String.fromCharCodes(chars)}"';
  // The end, with its extension, and as much of the start as fits.
  final dot = chars.lastIndexOf(".".codeUnitAt(0));
  final extension = dot > 0 ? chars.length - dot : 0;
  final tail = (extension + 4).clamp(8, longest ~/ 2);
  final head = String.fromCharCodes(chars.take(longest - 1 - tail));
  final end = String.fromCharCodes(chars.skip(chars.length - tail));
  return '"$head…$end"';
}

/// A chat that the form may offer to include.
typedef OfferedChat = ({String id, String title, bool held});

/// The pictures the user picks in the system's picker; none if they cancel.
typedef PickPictures = Future<List<XFile>> Function();

/// The media types of the pictures the client reads.
const _pictureTypes = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Picks pictures of [_pictureTypes], several at once.
Future<List<XFile>> _openPictures() => openFiles(
  acceptedTypeGroups: const [
    XTypeGroup(
      label: "Pictures",
      extensions: ["png", "jpg", "jpeg", "gif", "webp"],
      mimeTypes: _pictureTypes,
      uniformTypeIdentifiers: [
        "public.png",
        "public.jpeg",
        "com.compuserve.gif",
        "org.webmproject.webp",
      ],
    ),
  ],
);

/// Opens the feedback form, which sends by `send`, offers to include `chat`
/// if it is held, and takes the pictures that `pickPictures` gives.
Future<void> shareFeedback(
  BuildContext context,
  SendFeedback send, {
  OfferedChat? chat,
  PickPictures pickPictures = _openPictures,
}) => showDialog<void>(
  context: context,
  // The form takes a tap outside and Escape itself, which this turns off.
  barrierDismissible: false,
  builder: (_) =>
      FeedbackDialog(send: send, chat: chat, pickPictures: pickPictures),
);

/// Sends Lexe feedback: what the person writes, the screenshots they add,
/// each named by its place, and the offered chat while its box is checked.
/// A failure says why and keeps all it held. On success it closes and says
/// so. Escape and Cancel close it whatever it holds, and a tap outside
/// only while it holds nothing. It stays open while it sends. Open it by
/// [shareFeedback], whose route leaves that tap and Escape to it.
class FeedbackDialog extends StatefulWidget {
  const FeedbackDialog({
    super.key,
    required this.send,
    required this.chat,
    this.pickPictures = _openPictures,
  });

  final SendFeedback send;
  final OfferedChat? chat;
  final PickPictures pickPictures;

  @override
  State<FeedbackDialog> createState() => _FeedbackDialogState();
}

class _FeedbackDialogState extends State<FeedbackDialog> {
  final TextEditingController text = TextEditingController();

  /// The screenshots added, each a picture's file.
  final List<Uint8List> pictures = [];
  late final OfferedChat? chat;
  late bool include;

  /// Whether it reads the files just picked.
  bool reading = false;
  bool sending = false;

  /// Why the last send failed, or why picked files weren't added.
  String? failed;

  bool get empty => this.text.text.trim().isEmpty && this.pictures.isEmpty;

  @override
  void initState() {
    super.initState();
    // Keep the offered chat and its title for this dialog.
    final offered = this.widget.chat;
    this.chat = offered != null && offered.held ? offered : null;
    this.include = this.chat != null;
    // The button follows whether there is anything to send.
    this.text.addListener(() => this.setState(() {}));
  }

  @override
  void dispose() {
    this.text.dispose();
    super.dispose();
  }

  /// Adds the pictures the user picks, in order, up to the most a feedback
  /// holds, each of at most [maxPictureBytes] and all of at most
  /// [maxTotalBytes], reading none past the room left. Says why the first
  /// file it skips wasn't added, by its name. A pick that ends while the form
  /// sends adds nothing.
  Future<void> pick() async {
    final picked = await this.widget.pickPictures();
    if (!this.mounted || picked.isEmpty || this.sending) return;
    this.setState(() => this.reading = true);
    final added = <Uint8List>[];
    var held = this.pictures.fold(0, (sum, picture) => sum + picture.length);
    String? skipped;
    for (final file in picked) {
      // iOS and macOS give no media type, so the name tells it there.
      final mediaType = file.mimeType ?? lookupMimeType(file.name);
      if (mediaType == null || !_pictureTypes.contains(mediaType)) {
        skipped ??= feedback.notPicture;
      } else if (this.pictures.length + added.length >= maxPictures) {
        skipped ??= feedback.tooMany;
      } else {
        // A file moved or deleted since it was picked can't be read.
        try {
          final length = await file.length();
          if (length > maxPictureBytes) {
            skipped ??= feedback.tooLarge(file.name);
          } else if (held + length > maxTotalBytes) {
            skipped ??= feedback.tooMuch(file.name);
          } else {
            final picture = await file.readAsBytes();
            added.add(picture);
            held += picture.length;
          }
        } on Exception {
          skipped ??= feedback.unread(file.name);
        }
      }
    }
    if (!this.mounted) return;
    this.setState(() {
      this.reading = false;
      this.pictures.addAll(added);
    });
    this.show(skipped);
  }

  Future<void> send() async {
    if (this.sending) return;
    this.setState(() {
      this.sending = true;
      this.failed = null;
    });
    final route = ModalRoute.of(this.context)!;
    final chat = this.include ? this.chat?.id : null;
    String? failed;
    try {
      // So that "Sending" shows before the pictures are copied to the client.
      await WidgetsBinding.instance.endOfFrame;
      final error = await this.widget.send(this.text.text, this.pictures, chat);
      failed = error?.message;
    } on Exception {
      failed = feedback.notSent;
    } finally {
      if (this.mounted) this.setState(() => this.sending = false);
    }
    if (!this.mounted) return;
    if (failed != null) return this.show(failed);

    // Its own route goes, even under one opened above it since.
    final navigator = Navigator.of(this.context);
    final show = noticeSender(this.context);
    if (route.isCurrent) {
      navigator.pop();
    } else {
      navigator.removeRoute(route);
    }
    show(
      SnackBar(content: Text(feedback.sent), width: isDesktop ? 280 : null),
      replace: true,
    );
  }

  /// Shows why the last action failed, if it did, and reads it out.
  void show(String? failed) {
    this.setState(() => this.failed = failed);
    if (failed != null) announce(this.context, failed);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final secondary = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final chat = this.chat;
    final full = this.pictures.length >= maxPictures;
    final compact = AppAlertDialog.shortAboveKeyboard(context);
    final lines = compact ? 1 : 4;
    final dialog = AppAlertDialog(
      title: Text(feedback.title),
      // Twenty screenshots and a keyboard may outgrow a phone's screen.
      scrollable: true,
      content: SizedBox(
        width: 420,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            WordedField(
              label: feedback.label,
              example: feedback.placeholder,
              exampleLines: lines,
              decoration: InputDecoration(
                floatingLabelBehavior: FloatingLabelBehavior.always,
                // Above a keyboard the example leaves its room to the text.
                maintainHintSize: !compact,
              ),
              field: (decoration) => TextField(
                controller: this.text,
                enabled: !this.sending,
                autofocus: isDesktop,
                minLines: lines,
                maxLines: compact ? 2 : 8,
                textCapitalization: TextCapitalization.sentences,
                decoration: decoration,
              ),
            ),
            const SizedBox(height: Space.s300),
            // The count goes under the button where both don't fit.
            Wrap(
              spacing: Space.s300,
              runSpacing: Space.s200,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                OutlinedButton(
                  onPressed: this.sending || this.reading || full
                      ? null
                      : () => unawaited(this.pick()),
                  child: Text(feedback.add),
                ),
                if (this.pictures.isNotEmpty)
                  Text(feedback.count(this.pictures.length), style: secondary),
              ],
            ),
            if (this.pictures.isNotEmpty) ...[
              const SizedBox(height: Space.s300),
              Wrap(
                spacing: Space.s200,
                runSpacing: Space.s200,
                children: [
                  for (final (i, picture) in this.pictures.indexed)
                    _Thumbnail(
                      picture: picture,
                      place: i + 1,
                      onRemove: this.sending
                          ? null
                          : () =>
                                this.setState(() => this.pictures.removeAt(i)),
                    ),
                ],
              ),
            ],
            if (chat != null) ...[
              const SizedBox(height: Space.s200),
              CheckboxListTile(
                value: this.include,
                onChanged: this.sending
                    ? null
                    : (ticked) => this.setState(() => this.include = ticked!),
                controlAffinity: ListTileControlAffinity.leading,
                // The box stays put as the line under it shows.
                titleAlignment: ListTileTitleAlignment.top,
                contentPadding: EdgeInsets.zero,
                title: Text(feedback.include(chat.title)),
                subtitle: this.include
                    ? Text(feedback.included, style: secondary)
                    : null,
              ),
            ],
            const SizedBox(height: Space.s300),
            Text(feedback.foot, style: secondary),
            if (this.failed case final failed?) ...[
              const SizedBox(height: Space.s300),
              // Where the platform takes no announcements, it is read out
              // as it shows.
              Semantics(
                container: true,
                liveRegion: !MediaQuery.supportsAnnounceOf(context),
                child: ErrorLine(failed),
              ),
            ],
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: this.sending ? null : () => Navigator.of(context).pop(),
          child: Text(feedback.cancel),
        ),
        FilledButton(
          onPressed: this.sending || this.reading || this.empty
              ? null
              : this.send,
          style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
          child: this.sending
              ? Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    const Spinner(size: 16),
                    const SizedBox(width: Space.s200),
                    Flexible(child: WholeWords(feedback.sending)),
                  ],
                )
              : Text(feedback.send),
        ),
      ],
    );
    return PopScope(
      canPop: !this.sending,
      // Escape closes it as Back does. The scope keeps focus below this
      // action, ahead of the route's own, wherever it rests in the form.
      child: Actions(
        actions: {
          DismissIntent: CallbackAction<DismissIntent>(
            onInvoke: (_) => Navigator.maybePop(context),
          ),
        },
        child: FocusScope(
          autofocus: true,
          child: Stack(
            children: [
              // A tap outside the form closes it while it holds nothing to
              // lose.
              ModalBarrier(
                dismissible: this.empty,
                semanticsLabel: MaterialLocalizations.of(
                  context,
                ).modalBarrierDismissLabel,
              ),
              dialog,
            ],
          ),
        ),
      ),
    );
  }
}

/// The screenshot at `place`, drawn small, with its remove button at its
/// corner.
class _Thumbnail extends StatelessWidget {
  const _Thumbnail({
    required this.picture,
    required this.place,
    required this.onRemove,
  });

  /// The picture's file.
  final Uint8List picture;
  final int place;
  final VoidCallback? onRemove;

  /// Its side, in logical pixels.
  static const side = 64.0;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final dpr = MediaQuery.devicePixelRatioOf(context);
    final padded =
        Theme.of(context).materialTapTargetSize == MaterialTapTargetSize.padded;
    return SizedBox.square(
      dimension: side,
      child: Stack(
        fit: StackFit.expand,
        children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(LxRadius.r200),
            child: Image.memory(
              this.picture,
              // Decoded at its drawn size, not a photo's whole.
              cacheWidth: (side * dpr).round(),
              fit: BoxFit.cover,
              semanticLabel: feedback.screenshot(this.place),
              errorBuilder: (_, _, _) => ColoredBox(color: p.border),
            ),
          ),
          // A phone's tap target is the thumbnail's corner, 48 square, the
          // button drawn small in it.
          if (padded)
            Positioned(
              top: 0,
              right: 0,
              width: kMinInteractiveDimension,
              height: kMinInteractiveDimension,
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                excludeFromSemantics: true,
                onTap: this.onRemove,
              ),
            ),
          Positioned(
            top: Space.s100,
            right: Space.s100,
            child: IconButton.filledTonal(
              tooltip: feedback.remove(this.place),
              onPressed: this.onRemove,
              iconSize: 14,
              visualDensity: VisualDensity.compact,
              constraints: const BoxConstraints.tightFor(width: 24, height: 24),
              padding: EdgeInsets.zero,
              // Else a phone pads it in place, moving it off the corner.
              style: IconButton.styleFrom(
                tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              ),
              icon: const Icon(LxIcons.close),
            ),
          ),
        ],
      ),
    );
  }
}
