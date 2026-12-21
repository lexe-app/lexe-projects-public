// Sharing feedback: the form that sends Lexe what the person writes, the
// screenshots they add and, if they include it, the chat they had open, as
// Lexe can't read a chat. It says what the web's says.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/app_rs.dart' show FeedbackPicture;
import 'package:file_selector/file_selector.dart'
    show XFile, XTypeGroup, openFiles;
import 'package:flutter/material.dart';
import 'package:lexe_bot/store.dart' show SendFeedback;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show ErrorLine, Spinner, isDesktop;
import 'package:mime/mime.dart' show lookupMimeType;

/// The most screenshots a feedback holds, as the core's limit.
const maxPictures = 20;

/// What the form, and the actions that open it, say.
final feedback = (
  action: "Share feedback",
  title: "Share feedback",
  label: "Your feedback",
  placeholder: "What happened, and what did you expect?",
  add: "Add screenshots",
  count: (int n) => "$n of $maxPictures",
  remove: (String name) => "Remove $name",
  tooMany: "You can add up to $maxPictures screenshots.",
  notPicture: "Only PNG, JPEG, GIF and WebP pictures can be added.",
  include: (String title) => 'Include the chat "$title"',
  included:
      "Lexe's team will be able to read this whole chat: every message and "
      "reply, and what the agent read and did in it.",
  foot:
      "Lexe can't read your chats. This sends only what you put here, with "
      "your account number and app version.",
  cancel: "Cancel",
  send: "Send feedback",
  sending: "Sending",
  sent: "Sent. Thank you.",
);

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

/// Opens the feedback form, which sends by `send` and offers to include
/// `chat` if it is held.
Future<void> shareFeedback(
  BuildContext context,
  SendFeedback send, {
  OfferedChat? chat,
}) => showDialog<void>(
  context: context,
  builder: (_) =>
      FeedbackDialog(send: send, chat: chat != null && chat.held ? chat : null),
);

/// Sends Lexe feedback: what the person writes, the screenshots they add,
/// and `chat` if they tick it. A failure says why and keeps all it held;
/// once sent, it closes and says so. It doesn't close while it sends.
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
  final List<FeedbackPicture> pictures = [];
  bool include = false;
  bool sending = false;

  /// Why the last send failed, or why picked files weren't added.
  String? failed;

  bool get empty => this.text.text.trim().isEmpty && this.pictures.isEmpty;

  @override
  void initState() {
    super.initState();
    // The button follows whether there is anything to send.
    this.text.addListener(() => this.setState(() {}));
  }

  @override
  void dispose() {
    this.text.dispose();
    super.dispose();
  }

  /// Adds the pictures the user picks, up to the most a feedback holds.
  Future<void> pick() async {
    final picked = await this.widget.pickPictures();
    final added = <FeedbackPicture>[];
    for (final file in picked) {
      final mediaType = file.mimeType ?? lookupMimeType(file.name);
      if (mediaType == null || !_pictureTypes.contains(mediaType)) continue;
      final data = await file.readAsBytes();
      added.add(
        FeedbackPicture(name: file.name, mediaType: mediaType, data: data),
      );
    }
    if (!this.mounted || picked.isEmpty) return;
    final room = maxPictures - this.pictures.length;
    this.setState(() {
      this.failed = added.length > room
          ? feedback.tooMany
          : added.length < picked.length
          ? feedback.notPicture
          : null;
      this.pictures.addAll(added.take(room));
    });
  }

  Future<void> send() async {
    this.setState(() {
      this.sending = true;
      this.failed = null;
    });
    final chat = this.include ? this.widget.chat?.id : null;
    final error = await this.widget.send(this.text.text, this.pictures, chat);
    if (!this.mounted) return;
    if (error != null) {
      this.setState(() {
        this.sending = false;
        this.failed = error.message;
      });
      return;
    }
    final messenger = ScaffoldMessenger.maybeOf(this.context);
    Navigator.of(this.context).pop();
    messenger
      ?..hideCurrentSnackBar()
      ..showSnackBar(
        SnackBar(content: Text(feedback.sent), width: isDesktop ? 280 : null),
      );
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final secondary = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final chat = this.widget.chat;
    final full = this.pictures.length >= maxPictures;
    return PopScope(
      canPop: !this.sending,
      child: AlertDialog(
        title: Text(feedback.title),
        // Twenty screenshots and a keyboard may outgrow a phone's screen.
        scrollable: true,
        content: SizedBox(
          width: 420,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              TextField(
                controller: this.text,
                enabled: !this.sending,
                autofocus: isDesktop,
                minLines: 4,
                maxLines: 8,
                textCapitalization: TextCapitalization.sentences,
                decoration: InputDecoration(
                  labelText: feedback.label,
                  hintText: feedback.placeholder,
                  floatingLabelBehavior: FloatingLabelBehavior.always,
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
                    onPressed: this.sending || full
                        ? null
                        : () => unawaited(this.pick()),
                    child: Text(feedback.add),
                  ),
                  if (this.pictures.isNotEmpty)
                    Text(
                      feedback.count(this.pictures.length),
                      style: secondary,
                    ),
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
                        onRemove: this.sending
                            ? null
                            : () => this.setState(
                                () => this.pictures.removeAt(i),
                              ),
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
                ErrorLine(failed),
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
            onPressed: this.sending || this.empty ? null : this.send,
            style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
            child: this.sending
                ? Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      const Spinner(size: 16),
                      const SizedBox(width: Space.s200),
                      Text(feedback.sending),
                    ],
                  )
                : Text(feedback.send),
          ),
        ],
      ),
    );
  }
}

/// A screenshot added, drawn small, with its remove button at its corner.
class _Thumbnail extends StatelessWidget {
  const _Thumbnail({required this.picture, required this.onRemove});

  final FeedbackPicture picture;
  final VoidCallback? onRemove;

  /// Its side, in logical pixels.
  static const side = 64.0;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final dpr = MediaQuery.devicePixelRatioOf(context);
    return SizedBox.square(
      dimension: side,
      child: Stack(
        fit: StackFit.expand,
        children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(LxRadius.r200),
            child: Image.memory(
              this.picture.data,
              // Decoded at its drawn size, not a photo's whole.
              cacheWidth: (side * dpr).round(),
              fit: BoxFit.cover,
              semanticLabel: this.picture.name,
              errorBuilder: (_, _, _) => ColoredBox(color: p.border),
            ),
          ),
          Positioned(
            top: Space.s100,
            right: Space.s100,
            child: IconButton.filledTonal(
              tooltip: feedback.remove(this.picture.name),
              onPressed: this.onRemove,
              iconSize: 14,
              visualDensity: VisualDensity.compact,
              constraints: const BoxConstraints.tightFor(width: 24, height: 24),
              padding: EdgeInsets.zero,
              icon: const Icon(LxIcons.close),
            ),
          ),
        ],
      ),
    );
  }
}
