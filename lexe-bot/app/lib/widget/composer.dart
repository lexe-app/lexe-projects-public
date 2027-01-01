// The composer: where the user writes to the agent, and attaches files.

import 'dart:async' show StreamSubscription, unawaited;
import 'dart:convert' show utf8;
import 'dart:io' show Directory, File, FileSystemException;
import 'dart:math' show max;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show FailedCallException, maxAttachmentBytes, maxAttachments;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:file_selector/file_selector.dart' show XFile, openFiles;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:image_picker/image_picker.dart' show ImagePicker, ImageSource;
import 'package:image_picker_android/image_picker_android.dart'
    show ImagePickerAndroid;
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart'
    show ImagePickerPlatform;
import 'package:lexe_bot/level.dart' show modelExposure;
import 'package:lexe_bot/privacy.dart'
    show SendHold, modelChoiceUnavailable, teeRequired;
import 'package:lexe_bot/route/settings.dart' show openSettings;
import 'package:lexe_bot/send_key.dart' show SendKey, sendsMessage;
import 'package:lexe_bot/store.dart'
    show
        AttachedFile,
        ClientStore,
        ComposerFile,
        ComposerText,
        FailedFile,
        UploadingFile;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/attached.dart' show AttachedImage, pictureTypes;
import 'package:lexe_bot/widget/blocks.dart' show formatBytes;
import 'package:lexe_bot/widget/components.dart'
    show
        ErrorLine,
        Spinner,
        hideTextSelectionOverlay,
        isApple,
        isDesktop,
        phoneIconTarget,
        textHeight,
        textWidths;
import 'package:lexe_bot/widget/effort.dart' show EffortPicker;
import 'package:lexe_bot/widget/message_cap.dart' show OverCapPaste;
import 'package:lexe_bot/widget/model_switch.dart'
    show ChatModelPicker, ModelSwitchWarning;
import 'package:lexe_bot/widget/models.dart' show ModelPicker;
import 'package:lexe_bot/widget/pick_menu.dart' show PickPlacement;
import 'package:mime/mime.dart' show lookupMimeType;
import 'package:path_provider/path_provider.dart' show getTemporaryDirectory;

/// The files the user picks in the system's picker, several at once; none
/// if they cancel.
typedef PickFiles = Future<List<XFile>> Function();

typedef TakePhoto = Future<XFile?> Function();
typedef PickPhotos = Future<List<XFile>> Function(int limit);

Future<XFile?> _takePhoto() => ImagePicker().pickImage(
  source: ImageSource.camera,
  requestFullMetadata: false,
);

Future<List<XFile>> _pickPhotos(int limit) {
  final platform = ImagePickerPlatform.instance;
  if (platform is ImagePickerAndroid) platform.useAndroidPhotoPicker = true;
  return ImagePicker().pickMultiImage(limit: limit, requestFullMetadata: false);
}

enum _AttachmentSource {
  camera("Take photo", Icons.photo_camera_outlined),
  photos("Photos", LxIcons.image),
  files("Files", LxIcons.files);

  const _AttachmentSource(this.label, this.icon);

  final String label;
  final IconData icon;

  bool givesTemporaryName(String name) => switch (this) {
    camera => true,
    photos =>
      defaultTargetPlatform == TargetPlatform.iOS
          ? name.startsWith("image_picker_")
          : _androidPhotoPlaceholder.hasMatch(name),
    files => false,
  };

  /// A name for `file` that isn't in `taken`, and adds it, where the picker
  /// gave it one of its own; else the file's.
  String nameOf(XFile file, Set<String> taken) {
    final name = file.name;
    if (!this.givesTemporaryName(name)) return name;
    final dot = name.lastIndexOf(".");
    final suffix = dot > 0 ? name.substring(dot) : "";
    final available = _availableName("Photo", suffix, taken);
    taken.add(available);
    return available;
  }
}

// Android's Photo Picker can expose a media ID as the display name.
final _androidPhotoPlaceholder = RegExp(
  r"^(?:scaled_)?(?:image_picker|[0-9]+)(?:\.[^.]+)?$",
);

/// Deletes the copies of `files` that a phone's picker made for the app: those
/// in the app's own temporary folders. Any other file is the user's, and
/// stays, as every file that a desktop's picker gives does.
Future<void> _forgetPicked(List<XFile> files) async {
  if (isDesktop) return;
  // iOS's pickers copy to the first, and Android's to the second. Each
  // system's other one is a cache of the app's too.
  final folders = [
    for (final folder in [Directory.systemTemp, await getTemporaryDirectory()])
      if (await folder.exists()) await folder.resolveSymbolicLinks(),
  ];
  for (final file in files) {
    try {
      // The real path, as a link or a ".." can lead out of a folder.
      final path = await File(file.path).resolveSymbolicLinks();
      if (folders.any((folder) => path.startsWith("$folder/"))) {
        await File(path).delete();
      }
    } on FileSystemException {
      // It can be gone already.
    }
  }
}

String _refusedFolder(String folder) =>
    "Only files can be attached, so the folder $folder isn't attached.";

String _availableName(String stem, String suffix, Set<String> taken) {
  var name = "$stem$suffix";
  for (var n = 2; taken.contains(name); n++) {
    name = "$stem $n$suffix";
  }
  return name;
}

bool get _hasPhotoPicker => switch (defaultTargetPlatform) {
  TargetPlatform.iOS || TargetPlatform.android => true,
  _ => false,
};

/// Tasks and typed messages use the opening drawn beside the composer.
bool sendMessage(
  ClientStore store, {
  required String? chat,
  required rs.DrawnOpening? opening,
  required String text,
  List<rs.AttachmentView> attachments = const [],
}) {
  if (store.sendHold(chat) != null) return false;
  final open = store.chat.value;
  if (open != null &&
      open.id == chat &&
      open.modelChoices.isNotEmpty &&
      open.modelSelection?.outcome is rs.PendingModelSelectionOutcome) {
    return false;
  }
  final picks = chat == null ? store.takeNewChatPicks() : null;
  store.dispatch(
    chat == null && opening != null
        ? rs.SendFromOpeningIntent(
            opening: opening,
            text: text,
            model: picks?.model,
            effort: picks?.effort,
            namesEffort: picks?.namesEffort ?? false,
            attachments: attachments,
          )
        : rs.SendIntent(
            chat: chat,
            text: text,
            model: picks?.model,
            effort: picks?.effort,
            namesEffort: picks?.namesEffort ?? false,
            attachments: attachments,
          ),
  );
  return true;
}

/// The composer for `chat`, or for a new chat. It grows with its text. On a
/// desktop, Enter sends or breaks the line, as [sendsMessage] says; Escape
/// stops a turn.
/// While a turn runs and the composer is empty, its button stops the turn.
///
/// Its attach button picks files, which upload at once and show as chips
/// above the field until sent, or a picture as a tile; a paste that would
/// take the text past the core's cap is one such file. Send waits while any
/// uploads, and takes files with no text.
///
/// Under the field, a bar holds the attach button, the pickers of the model
/// and its reasoning effort, and Send or Stop. The pickers set the open
/// chat's, or what a new chat starts with.
///
/// It tells the client when it gains focus (`focus`), at each keystroke that
/// changes the text (`typing`) and at each pointer down in it (`tap`), for
/// the client to wake the home and warm the model's cache. It keeps each
/// chat's unsent text and files.
///
/// An incognito chat's unsent text and pictures are the client's alone: the
/// composer shows what [rs.ChatView.incognito] holds and tells the client
/// each change. Such a chat takes pictures only, and one message at a time.
class Composer extends StatefulWidget {
  const Composer({
    super.key,
    required this.store,
    required this.chat,
    required this.run,
    this.opening,
    this.autofocus = false,
    this.compact = false,
    this.onChat,
    this.onSend,
    this.pickFiles = openFiles,
    this.takePhoto = _takePhoto,
    this.pickPhotos = _pickPhotos,
  });

  final ClientStore store;

  /// None for a new chat.
  final String? chat;
  final rs.DrawnOpening? opening;

  /// The turn's run, while the composer's button can stop it.
  final rs.RunView? run;
  final bool autofocus;

  /// Places the field and its icon buttons on one row, and the pickers on the
  /// next.
  final bool compact;

  static const _fieldInset = Space.s200 + 2;

  static String _hint({required bool begun}) =>
      begun ? "Reply to lexe.bot" : "Ask lexe.bot to do something";

  /// Whether the hint for `chat`, or for a new chat, takes more than a line in
  /// a composer this wide.
  static bool hintWraps(
    BuildContext context,
    double composerWidth, {
    required String? chat,
  }) =>
      textWidths(
        context,
        _hint(begun: chat != null),
        style: context.fonts.fontBody,
      ).line >
      composerWidth - 2 * (Space.s200 + _fieldInset);

  /// The height of a compact composer with no draft: its field's row, and its
  /// pickers'.
  static double compactHeight(BuildContext context) =>
      max(
        kMinInteractiveDimension,
        textHeight(
          context,
          " ",
          style: context.fonts.fontBody.copyWith(height: kTextHeightNone),
          maxWidth: double.infinity,
        ),
      ) +
      kMinInteractiveDimension;

  final ValueChanged<String?>? onChat;

  /// Called after each message it sends.
  final VoidCallback? onSend;
  final PickFiles pickFiles;
  final TakePhoto takePhoto;
  final PickPhotos pickPhotos;

  @override
  State<Composer> createState() => ComposerState();
}

/// The largest file a message may carry, in bytes, and how many it may.
final int _maxBytes = maxAttachmentBytes();
final int _maxFiles = maxAttachments();

enum _ModelRequestKind { legacy, choice, completed }

/// An incognito chat's draft, which the client holds. The client answers each
/// text it is told with a view of it, in order, and changes the text itself as
/// it sends the draft or gives back a message that got no answer.
class _IncognitoDraft {
  _IncognitoDraft({
    required this.chat,
    required this._dispatch,
    required this.view,
  });

  final String chat;
  final void Function(rs.Intent) _dispatch;

  /// What the client last said of it.
  rs.IncognitoView view;

  /// The field's text.
  late String _text = this.view.text;

  /// The texts told whose views haven't come.
  final List<String> _told = [];

  /// Takes the field's `text`, and tells the client if it is new.
  void write(String text) {
    if (text == this._text) return;
    this._text = text;
    this._told.add(text);
    this._dispatch(rs.SetIncognitoDraftIntent(chat: this.chat, text: text));
  }

  /// Sends `answer` with the draft's pictures in place of the field's text,
  /// which stays in the field.
  void sendInstead(String answer) {
    final text = this._text;
    // A draft sent leaves none.
    this._told.addAll([answer, "", if (text.isNotEmpty) text]);
    this._dispatch(rs.SetIncognitoDraftIntent(chat: this.chat, text: answer));
    this._dispatch(rs.SendIncognitoIntent(chat: this.chat));
    this._dispatch(rs.SetIncognitoDraftIntent(chat: this.chat, text: text));
  }

  /// Takes the client's `view`. Gives the text for the field if the client
  /// changed it.
  String? take(rs.IncognitoView view) {
    final before = this.view.text;
    this.view = view;
    final text = view.text;
    final told = this._told.indexOf(text);
    if (told >= 0) {
      this._told.removeRange(0, told + 1);
      return null;
    }
    if (text == before) return null;
    // A text told since is over the client's, so the field tells it again.
    if (this._told.isEmpty) this._text = text;
    return text;
  }
}

class ComposerState extends State<Composer> {
  final TextEditingController controller = TextEditingController();
  final FocusNode focusNode = FocusNode(debugLabel: "Composer");
  late final StreamSubscription<ComposerText> composerTexts;

  /// Why each file the user last picked or dropped and the composer refused
  /// wasn't attached, by name.
  List<String> refused = const [];

  bool _pickingAttachment = false;

  // Compare with the prior choice on a retry and with the finished choice
  // after it completes. Only show the outcomes of a pick made on this visit.
  ({String model, rs.ModelSelectionView? selection, _ModelRequestKind kind})?
  _modelRequest;
  VoidCallback? cancelModelWarning;

  rs.ChatView? get openChat {
    final chat = this.widget.store.chat.value;
    return chat?.id == this.widget.chat ? chat : null;
  }

  String? get pendingModel {
    final choice = this.openChat?.modelSelection;
    if (choice == null || choice.outcome is! rs.PendingModelSelectionOutcome) {
      return null;
    }
    return choice.model;
  }

  String get draftKey => this.widget.chat ?? "";

  /// The client's draft of an incognito chat, or none for a saved one. Held
  /// rather than read from the chat, so that nothing typed as the chat ends
  /// is kept as a saved chat's draft.
  _IncognitoDraft? _incognito;

  _IncognitoDraft? _openIncognito() => switch (this.openChat) {
    rs.ChatView(:final id, incognito: final view?) => _IncognitoDraft(
      chat: id,
      dispatch: this.widget.store.dispatch,
      view: view,
    ),
    _ => null,
  };

  List<ComposerFile> get files => switch (this._incognito) {
    final draft? => [
      for (final image in draft.view.images) ComposerFile.attached(image),
    ],
    null => this.widget.store.files(this.draftKey).value,
  };

  String get _savedText =>
      this._incognito?.view.text ??
      this.widget.store.drafts[this.draftKey] ??
      "";

  @override
  void initState() {
    super.initState();
    this._incognito = this._openIncognito();
    this.controller.text = this._savedText;
    this.controller.addListener(this.onTextChanged);
    this.focusNode.addListener(this.onFocusChanged);
    this.composerTexts = this.widget.store.composer.listen((fill) {
      if (fill.draft != this.draftKey) return;
      this.setText(fill.text);
      this.focusNode.requestFocus();
    });
    this.widget.store.files(this.draftKey).addListener(this.onFilesChanged);
    this.widget.store.chat.addListener(this.onChatChanged);
  }

  @override
  void didUpdateWidget(Composer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.chat != this.widget.chat) {
      this.cancelModelWarning?.call();
      final oldKey = oldWidget.chat ?? "";
      this.widget.store.files(oldKey).removeListener(this.onFilesChanged);
      this.widget.store.files(this.draftKey).addListener(this.onFilesChanged);
      this.refused = const [];
      this._modelRequest = null;
      this._incognito = this._openIncognito();
      this.setText(this._savedText);
      // Focus in one chat is focus in the next.
      this.onFocusChanged();
    }
  }

  @override
  void dispose() {
    this.cancelModelWarning?.call();
    this.composerTexts.cancel().ignore();
    this.widget.store.chat.removeListener(this.onChatChanged);
    if (!this.widget.store.isClosed) {
      this.widget.store
          .files(this.draftKey)
          .removeListener(this.onFilesChanged);
    }
    this.controller.dispose();
    this.focusNode.dispose();
    super.dispose();
  }

  void onFilesChanged() => this.setState(() {});

  // A rename can turn Done into Changed before the next frame.
  void onChatChanged() {
    final chat = this.openChat;
    if ((this._incognito, chat?.incognito) case (final draft?, final view?)) {
      if (draft.take(view) case final text?) this.setText(text);
    }
    final request = this._modelRequest;
    final choice = chat?.modelSelection;
    if (chat == null) {
      this._modelRequest = null;
    } else if (request != null && choice != request.selection) {
      this._modelRequest = switch (request.kind) {
        _ModelRequestKind.completed => null,
        _ModelRequestKind.choice
            when choice?.model == request.model &&
                choice?.outcome is rs.DoneModelSelectionOutcome =>
          (
            model: request.model,
            selection: choice,
            kind: _ModelRequestKind.completed,
          ),
        _ when choice?.outcome is rs.DoneModelSelectionOutcome => null,
        _ => (model: request.model, selection: null, kind: request.kind),
      };
    }
    this.setState(() {});
  }

  /// Sets the text, with the cursor at its end. The field's `onChanged` isn't
  /// called for it, so a restored draft or a rewind's text sends no `typing`.
  void setText(String text) {
    this.controller.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
  }

  void onFocusChanged() {
    if (this.focusNode.hasFocus) {
      this.widget.store.dispatch(rs.FocusIntent(chat: this.widget.chat));
    }
  }

  void onTyped(String _) {
    this.widget.store.dispatch(rs.TypingIntent(chat: this.widget.chat));
  }

  void onPointerDown(PointerDownEvent _) {
    this.widget.store.dispatch(rs.TapIntent(chat: this.widget.chat));
  }

  void onTextChanged() {
    final text = this.controller.text;
    if (this._incognito case final draft?) {
      draft.write(text);
    } else if (text.isEmpty) {
      this.widget.store.drafts.remove(this.draftKey);
    } else {
      this.widget.store.drafts[this.draftKey] = text;
    }
    // The send and stop buttons follow the text.
    this.setState(() {});
  }

  SendHold? get hold => this.widget.store.sendHold(this.widget.chat);

  /// Whether the chat takes a message now: an incognito one's turns take none.
  bool get _takesMessage =>
      this._incognito == null || this.openChat?.run == rs.RunView.idle;

  /// A draft waits for model switches and uploads, including failed files.
  /// An incognito chat's waits for the chat's turn too.
  bool get draftReady {
    if (this.pendingModel != null || !this._takesMessage) return false;
    final files = this.files;
    if (files.any((file) => file.state is! AttachedFile)) return false;
    return this.controller.text.trim().isNotEmpty || files.isNotEmpty;
  }

  void send() {
    if (!this.draftReady) return;
    if (this._incognito case final draft?) {
      unawaited(this._sendIncognito(draft));
      return;
    }
    final chat = this.widget.chat;
    final attachments = [
      for (final file in this.files)
        if (file.state case AttachedFile(:final attachment)) attachment,
    ];
    final sent = sendMessage(
      this.widget.store,
      chat: chat,
      opening: this.widget.opening,
      text: this.controller.text.trim(),
      attachments: attachments,
    );
    if (!sent) return;
    this.widget.store.clearFiles(this.draftKey);
    this.setState(() {
      this._modelRequest = null;
      this.refused = const [];
    });
    this.setText("");
    this.widget.onSend?.call();
  }

  /// Sends `text`, an answer that a card offers, as an incognito chat's
  /// message. The draft's text stays, and its pictures go along.
  Future<void> answer(String text) async {
    if (this._incognito case final draft? when this._takesMessage) {
      await this._sendIncognito(draft, answer: text);
    }
  }

  /// Sends the incognito chat's `draft`, or `answer` in place of its text. The
  /// client empties the draft unless it refuses it. A route outside a TEE is
  /// confirmed first.
  Future<void> _sendIncognito(_IncognitoDraft draft, {String? answer}) async {
    final store = this.widget.store;
    final chat = draft.chat;
    if (store.sendHold(chat) != null || this.cancelModelWarning != null) return;
    if (this.openChat?.incognito?.confirm case final confirm?) {
      bool current() =>
          this.mounted &&
          this.widget.store == store &&
          this.widget.chat == chat &&
          (answer == null ? this.draftReady : this._takesMessage) &&
          this.openChat?.incognito?.confirm == confirm;

      final confirmed = await this.confirmModelSwitch(
        confirm.model,
        confirm.level,
        sharedMemory: this._sharesMemory,
        current: current,
      );
      if (confirmed == null || !current()) return;
      store.dispatch(
        rs.ChooseModelIntent(
          chat: chat,
          model: confirm.model,
          seen: confirm.seen,
          warning: confirmed,
        ),
      );
    }
    if (answer == null) {
      store.dispatch(rs.SendIncognitoIntent(chat: chat));
    } else {
      draft.sendInstead(answer);
    }
    this.setState(() {
      this._modelRequest = null;
      this.refused = const [];
    });
    this.widget.onSend?.call();
  }

  bool get _sharesMemory =>
      this.widget.store.settings.value?.privacy?.inForce.nonTeeMemoryAllowed ??
      false;

  Future<void> attach() async {
    if (this._pickingAttachment) return;
    final draft = this.draftKey;
    final incognito = this._incognito != null;
    final store = this.widget.store;
    bool stillHere() =>
        this.mounted &&
        identical(this.widget.store, store) &&
        !store.isClosed &&
        this.draftKey == draft;

    this._pickingAttachment = true;
    try {
      final source = _hasPhotoPicker
          ? await this._attachmentMenu(photosFit: this.files.length < _maxFiles)
          : _AttachmentSource.files;
      if (source == null || !stillHere()) return;
      final remaining = _maxFiles - this.files.length;
      final picked = switch (source) {
        _AttachmentSource.camera => [?(await this.widget.takePhoto())],
        _AttachmentSource.photos =>
          remaining > 0 ? await this.widget.pickPhotos(remaining) : <XFile>[],
        _AttachmentSource.files => await this.widget.pickFiles(),
      };
      try {
        if (stillHere()) await this._take(picked, source: source);
      } finally {
        if (incognito) await _forgetPicked(picked);
      }
    } on PlatformException catch (error) {
      if (!stillHere()) return;
      final why = switch (error.code) {
        "camera_access_denied" ||
        "camera_access_restricted" => "Camera access was denied.",
        "no_available_camera" => "No camera is available.",
        _ => "Couldn't open the attachment picker.",
      };
      this.setState(() => this.refused = [why]);
    } finally {
      this._pickingAttachment = false;
    }
  }

  Future<_AttachmentSource?> _attachmentMenu({required bool photosFit}) {
    hideTextSelectionOverlay(this.focusNode);
    return showModalBottomSheet<_AttachmentSource>(
      context: this.context,
      isScrollControlled: true,
      useSafeArea: true,
      requestFocus: false,
      builder: (context) => Padding(
        padding: EdgeInsets.only(
          bottom: MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: SafeArea(
          top: false,
          child: SingleChildScrollView(
            padding: const EdgeInsets.only(bottom: Space.s200),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final source in _AttachmentSource.values)
                  ListTile(
                    enabled: source != _AttachmentSource.photos || photosFit,
                    leading: Icon(source.icon),
                    title: Text(source.label),
                    minTileHeight: kMinInteractiveDimension,
                    onTap: () => Navigator.pop(context, source),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// Attaches `text`, pasted, as a text file: "Pasted text.txt", numbered
  /// from the second.
  void pasteAsFile(String text) {
    if (this._incognito != null) {
      this.setState(
        () => this.refused = const [
          "The text you pasted is too long for a message, so it isn't added.",
        ],
      );
      return;
    }
    final taken = {for (final file in this.files) file.name};
    final name = _availableName("Pasted text", ".txt", taken);
    // A file in memory is named by its path.
    final file = XFile.fromData(
      utf8.encode(text),
      path: name,
      mimeType: "text/plain",
    );
    unawaited(this.take([file]));
  }

  /// Uploads each of `files` the composer takes: one over the limit, past
  /// the most a message carries, or that can't be read, is refused at once,
  /// by name, as is each of `folders`.
  Future<void> take(List<XFile> files, {List<String> folders = const []}) =>
      this._take(files, folders: folders);

  Future<void> _take(
    List<XFile> files, {
    List<String> folders = const [],
    _AttachmentSource source = _AttachmentSource.files,
  }) async {
    if (files.isEmpty && folders.isEmpty) return;
    if (this._incognito case final draft?) {
      await this._takeImages(draft, files, folders: folders, source: source);
      return;
    }
    final draft = this.draftKey;
    final store = this.widget.store;
    final refused = folders.map(_refusedFolder).toList();
    final taken = {for (final file in files) file.name};
    for (final file in files) {
      int? size;
      try {
        size = await file.length();
      } on FileSystemException {
        // Report the read failure under the name shown to the user.
      }
      if (store.isClosed) return;
      final attached = store.files(draft).value;
      taken.addAll(attached.map((file) => file.name));
      final name = source.nameOf(file, taken);
      if (size == null) {
        refused.add("$name can't be read.");
      } else if (attached.length >= _maxFiles) {
        refused.add(
          "A message can have at most $_maxFiles files, so $name "
          "isn't attached.",
        );
      } else if (size > _maxBytes) {
        refused.add("$name is over ${formatBytes(_maxBytes)}.");
      } else {
        final mediaType = file.mimeType ?? lookupMimeType(file.name) ?? "";
        unawaited(
          store.attach(
            draft,
            name: name,
            size: size,
            mediaType: mediaType,
            read: file.readAsBytes,
          ),
        );
      }
    }
    if (this.mounted && this.draftKey == draft) {
      this.setState(() => this.refused = refused);
    }
  }

  /// Adds each picture of `files` to `draft`, one after another, and refuses
  /// the rest by name.
  Future<void> _takeImages(
    _IncognitoDraft draft,
    List<XFile> files, {
    required List<String> folders,
    required _AttachmentSource source,
  }) async {
    final store = this.widget.store;
    // More than one picture can be refused for the same reason.
    final refused = folders.map(_refusedFolder).toSet();
    final taken = {
      for (final file in files) file.name,
      for (final image in draft.view.images) ?image.name,
    };
    for (final file in files) {
      final name = source.nameOf(file, taken);
      final mediaType = file.mimeType ?? lookupMimeType(file.name) ?? "";
      if (!pictureTypes.contains(mediaType)) {
        refused.add(
          "An incognito chat takes JPEG, PNG, GIF and WebP images, so $name "
          "isn't attached.",
        );
        continue;
      }
      try {
        if (await file.length() > _maxBytes) {
          refused.add("$name is over ${formatBytes(_maxBytes)}.");
          continue;
        }
        final data = await file.readAsBytes();
        if (store.isClosed) return;
        await store.attachIncognito(draft.chat, name, mediaType, data);
      } on FileSystemException {
        refused.add("$name can't be read.");
      } on FailedCallException catch (e) {
        refused.add(e.error.message);
      }
    }
    if (this.mounted && identical(this._incognito, draft)) {
      this.setState(() => this.refused = refused.toList());
    }
  }

  void stop() {
    final chat = this.widget.chat;
    if (chat != null) this.widget.store.dispatch(rs.StopIntent(chat: chat));
  }

  /// The menu delivers a pick after the frame. A Free pick must never
  /// become a saved preference if the plan changes in the meantime.
  void pickModel(
    String model,
    String? chat, {
    required bool free,
    required rs.PrivacyView? privacy,
    String? seen,
  }) {
    if (!this.mounted ||
        this.widget.chat != chat ||
        (this.openChat?.modelChoices.isNotEmpty ?? false) ||
        this.pendingModel != null) {
      return;
    }
    final store = this.widget.store;
    final options = store.modelOptions;
    if (free != options.free || !options.offers(model, store.modelOf(chat))) {
      return;
    }

    final target = options.models.firstWhere((m) => m.id == model);
    if (target.level != rs.PrivacyLevelView.tee &&
        teeRequired(store.destination(chat), store.settings.value?.privacy)) {
      return;
    }
    if (chat != null) {
      if (seen != null && target.level == rs.PrivacyLevelView.tee) {
        final before = this.openChat?.modelSelection;
        this.setState(() {
          this._modelRequest = (
            model: model,
            selection: before,
            kind: _ModelRequestKind.legacy,
          );
        });
        store.dispatch(
          rs.SelectModelIntent(chat: chat, model: model, seen: seen),
        );
      } else {
        this.setState(() => this._modelRequest = null);
        store.dispatch(rs.SetModelIntent(chat: chat, model: model));
      }
    } else {
      if (privacy != store.privacyControls) return;
      store.newChatModel.value = model;
      if (!free) this.rememberModel(model, privacy);
    }
    if (isDesktop) this.focusNode.requestFocus();
  }

  Future<void> chooseModel(String chat, rs.ModelChoiceOption option) async {
    if (!this.mounted || this.cancelModelWarning != null) return;
    final store = this.widget.store;
    final restrictions = store.settings.value?.privacy?.inForce;

    bool current() =>
        this.mounted &&
        this.widget.store == store &&
        this.widget.chat == chat &&
        this.pendingModel == null &&
        store.settings.value?.privacy?.inForce == restrictions &&
        (this.openChat?.modelChoices.contains(option) ?? false) &&
        modelChoiceUnavailable(
              option,
              teeOnly: restrictions?.teeOnly ?? false,
            ) ==
            null;

    final seen = option.seen;
    if (seen == null || !current()) return;
    var warning = rs.ModelChoiceWarning.none;
    if (option.warns && option.level != rs.PrivacyLevelView.tee) {
      final confirmed = await this.confirmModelSwitch(
        option.model,
        option.level,
        sharedMemory: this._sharesMemory,
        current: current,
      );
      if (confirmed == null || !current()) return;
      warning = confirmed;
    }

    final before = this.openChat?.modelSelection;
    this.setState(() {
      this._modelRequest = (
        model: option.model,
        selection: before,
        kind: _ModelRequestKind.choice,
      );
    });
    store.dispatch(
      rs.ChooseModelIntent(
        chat: chat,
        model: option.model,
        seen: seen,
        warning: warning,
      ),
    );
  }

  Future<rs.ModelChoiceWarning?> confirmModelSwitch(
    String model,
    rs.PrivacyLevelView? level, {
    required bool sharedMemory,
    required bool Function() current,
  }) async {
    final store = this.widget.store;
    final navigator = Navigator.of(this.context, rootNavigator: true);
    final route = DialogRoute<rs.ModelChoiceWarning>(
      context: this.context,
      barrierColor: DialogTheme.of(this.context).barrierColor ?? Colors.black54,
      themes: InheritedTheme.capture(from: this.context, to: navigator.context),
      builder: (context) => ModelSwitchWarning(
        name: store.modelName(model),
        level: level,
        sharedMemory: sharedMemory,
        // The account keeps nothing of an incognito chat.
        suppressible: this._incognito == null,
      ),
    );
    var cancelled = false;
    void cancel() {
      if (cancelled) return;
      cancelled = true;
      // The chat can change while the composer rebuilds or is disposed.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) navigator.removeRoute(route);
      });
      WidgetsBinding.instance.ensureVisualUpdate();
    }

    void recheck() {
      if (!current()) cancel();
    }

    this.cancelModelWarning = cancel;
    store.chat.addListener(recheck);
    store.settings.addListener(recheck);
    try {
      final warning = await navigator.push(route);
      return !cancelled && current() ? warning : null;
    } finally {
      store.settings.removeListener(recheck);
      store.chat.removeListener(recheck);
      this.cancelModelWarning = null;
    }
  }

  void rememberModel(String model, rs.PrivacyView? privacy) {
    final store = this.widget.store;
    if (privacy != null && !privacy.inForce.teeOnly) {
      // The next new chat keeps the queued default.
      if (privacy.lastEdit?.outcome == rs.PrivacyEditOutcome.pending) return;
      final saved = privacy.asked.unlockedModel;
      final choice = rs.LastUsedModelChoiceView(model: model);
      if (saved is! rs.FixedModelChoiceView && saved != choice) {
        store.setPrivacy(
          privacy,
          rs.UnlockedModelPrivacyChangeView(value: choice),
        );
      }
      return;
    }

    final settings = store.settings.value;
    if (settings != null && !settings.modelFixed && settings.model != model) {
      store.setSettings(model: model);
    }
  }

  /// Sets `chat`'s reasoning effort, null for the model's default. With none
  /// open, sets the new chat's, which the core writes as the settings' for
  /// new chats too unless they fix theirs.
  void pickEffort(String? effort, String? chat) {
    // As a model's pick, it can come after another chat opened.
    if (!this.mounted || this.widget.chat != chat) return;
    final store = this.widget.store;
    if (chat != null) {
      store.dispatch(rs.SetEffortIntent(chat: chat, effort: effort));
    } else {
      store.pickNewChatEffort(effort);
    }
    if (isDesktop) this.focusNode.requestFocus();
  }

  /// On a desktop: the key that sends does; an Enter that doesn't falls
  /// through to the field, which breaks the line.
  KeyEventResult onKey(FocusNode node, KeyEvent event) {
    if (!isDesktop || event is KeyUpEvent) return KeyEventResult.ignored;
    if (sendsMessage(event, this.controller.value, SendKey.at(this.context))) {
      this.send();
      return KeyEventResult.handled;
    }
    if (event.logicalKey == LogicalKeyboardKey.escape &&
        this.widget.run != null) {
      this.stop();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    return ListenableBuilder(
      listenable: Listenable.merge([
        store.credits,
        store.homes,
        store.models,
        store.newChatModel,
        store.newChatEffort,
        store.settings,
        if (this._incognito != null) store.blocks,
      ]),
      builder: (context, _) => this.composer(context),
    );
  }

  Widget composer(BuildContext context) {
    final p = LxPalette.of(context);
    final files = this.files;
    final compact = this.widget.compact;
    final empty = this.controller.text.trim().isEmpty && files.isEmpty;
    final incognito = this._incognito != null;
    // An incognito chat takes no message during a turn.
    final stops = this.widget.run != null && (empty || incognito);
    final chat = this.widget.chat;
    // An incognito chat opens before its first message.
    final begun =
        chat != null && !(incognito && this.widget.store.blocks.length == 0);
    final hint = compact && begun ? "Reply" : Composer._hint(begun: begun);
    final attach = IconButton(
      tooltip: incognito ? "Attach images" : "Attach files",
      onPressed: () => unawaited(this.attach()),
      color: p.fgSecondary,
      icon: const Icon(LxIcons.attach, size: 20),
    );
    final send = _ComposerButton(
      stops: stops,
      muted: this.widget.run == rs.RunView.waitingApproval,
      enabled: stops || (this.draftReady && this.hold == null),
      onPressed: stops ? this.stop : this.send,
    );
    final field = this.field(context, hint: hint, compact: compact);
    final pickers = this.pickers(compact: compact);

    return DecoratedBox(
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r400),
        border: Border.all(color: p.border),
        boxShadow: const [
          BoxShadow(
            color: Color(0x0f000000),
            blurRadius: 16,
            offset: Offset(0, 4),
          ),
        ],
      ),
      child: Padding(
        padding: compact
            ? const EdgeInsets.symmetric(horizontal: Space.s200)
            : const EdgeInsets.fromLTRB(
                Space.s200,
                Space.s100,
                Space.s200,
                Space.s200,
              ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: EdgeInsets.symmetric(
                horizontal: compact ? 0 : Composer._fieldInset,
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (files.isNotEmpty) ...[
                    const SizedBox(height: Space.s200),
                    Wrap(
                      spacing: Space.s200,
                      runSpacing: Space.s200,
                      children: [
                        for (final file in files) this.fileOf(context, file),
                      ],
                    ),
                  ],
                  if (files.any((file) => file.isImage))
                    this.imageLine(context),
                  for (final why in this.refused) ...[
                    const SizedBox(height: Space.s200),
                    ErrorLine(why),
                  ],
                  Row(
                    children: [
                      if (compact) attach,
                      Expanded(child: field),
                      if (compact) send,
                    ],
                  ),
                  for (final notice in [
                    ?this.modelNotice(context),
                    if (this.hold case final hold?
                        when this.pendingModel == null)
                      this.privacyNotice(context, hold),
                  ])
                    Padding(
                      padding: const EdgeInsets.only(bottom: Space.s100),
                      child: Semantics(
                        container: true,
                        liveRegion: true,
                        child: notice,
                      ),
                    ),
                ],
              ),
            ),
            if (compact)
              pickers
            else
              Row(
                children: [
                  attach,
                  Expanded(child: pickers),
                  const SizedBox(width: Space.s200),
                  send,
                ],
              ),
          ],
        ),
      ),
    );
  }

  Widget privacyNotice(BuildContext context, SendHold hold) {
    final store = this.widget.store;
    final home = store.destination(this.widget.chat)!.name;
    final message = switch (hold) {
      SendHold.waiting =>
        "Waiting for $home to report how it connects to models.",
      SendHold.route =>
        "$home sends messages outside a TEE. Start a new chat on a home "
            "that uses a TEE.",
      SendHold.unknown => "We can’t tell if this model runs in a TEE.",
      SendHold.model => "This model runs outside a TEE. TEE models only is on.",
    };
    return Wrap(
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: Space.s100,
      children: [
        Text(
          message,
          style: context.fonts.fontUI.copyWith(
            color: LxPalette.of(context).fgSecondary,
            fontSize: Fonts.size100,
          ),
        ),
        if (hold != SendHold.waiting && store.privacyControls != null)
          TextButton(
            onPressed: () => openSettings(
              context,
              store,
              onChat: this.widget.onChat ?? store.openChat,
              privacy: true,
            ),
            child: const Text("Turn off TEE models only"),
          ),
      ],
    );
  }

  Widget? modelNotice(BuildContext context) {
    final chat = this.openChat;
    final choice = chat?.modelSelection;
    if (chat == null || choice == null) return null;
    final request = this._modelRequest;
    final completed = request?.kind == _ModelRequestKind.completed;
    final pickedHere =
        request?.model == choice.model &&
        (completed
            ? choice == request?.selection
            : choice != request?.selection);
    if (!pickedHere && choice.outcome is! rs.PendingModelSelectionOutcome) {
      return null;
    }
    final style = context.fonts.fontUI.copyWith(
      color: LxPalette.of(context).fgSecondary,
      fontSize: Fonts.size100,
    );
    switch (choice.outcome) {
      case rs.PendingModelSelectionOutcome():
        return Text("Switching model…", style: style);
      case rs.RefusedModelSelectionOutcome(:final message):
        return ErrorLine(message);
      case rs.ChangedModelSelectionOutcome():
        return Text(
          "The chat changed since you chose a model. Choose again.",
          style: style,
        );
      case rs.DoneModelSelectionOutcome():
        if (!completed) return null;
        final name = this.widget.store.modelName(choice.model);
        final option = chat.modelChoices
            .where((option) => option.model == choice.model)
            .firstOrNull;
        final exposure = option == null
            ? ""
            : " · ${modelExposure(option.level)}";
        return Text("Switched to $name$exposure", style: style);
    }
  }

  /// A file in the composer: a picture's tile, unless it failed to upload
  /// or can't be drawn, else its chip.
  Widget fileOf(BuildContext context, ComposerFile file) {
    final store = this.widget.store;
    void remove() {
      if ((this._incognito, file.state) case (
        final draft?,
        AttachedFile(:final attachment),
      )) {
        store.dispatch(
          rs.RemoveIncognitoImageIntent(
            chat: draft.chat,
            image: attachment.hash,
          ),
        );
      } else {
        store.removeFile(this.draftKey, file);
      }
    }

    final chip = _FileChip(
      file: file,
      onRetry: file.canRetry
          ? () => unawaited(store.retryFile(this.draftKey, file))
          : null,
      onRemove: remove,
    );
    if (!pictureTypes.contains(file.mediaType) || file.state is FailedFile) {
      return chip;
    }
    final px = _PictureTile.side * MediaQuery.devicePixelRatioOf(context);
    return _PictureTile(
      file: file,
      image: AttachedImage(
        id: switch (file.state) {
          AttachedFile(:final attachment) => attachment,
          _ => file,
        },
        px: px.ceil(),
        fill: true,
        bytes: () => store.composerPicture(file),
        thumbnails: store.thumbnails,
        keep: file.state is AttachedFile,
      ),
      chip: chip,
      onRemove: remove,
    );
  }

  Widget imageLine(BuildContext context) {
    final store = this.widget.store;
    if (store.seesImages(store.modelOf(this.widget.chat))) {
      return const SizedBox.shrink();
    }
    return Padding(
      padding: const EdgeInsets.only(top: Space.s200),
      child: Text(
        this._incognito == null
            ? "This model can't see images, so it gets the file but not "
                  "the picture."
            : "This model can't see images.",
        style: context.fonts.fontUI.copyWith(
          color: LxPalette.of(context).fgSecondary,
          fontSize: Fonts.size100,
        ),
      ),
    );
  }

  /// The field, at the box's full width.
  Widget field(
    BuildContext context, {
    required String hint,
    required bool compact,
  }) {
    final p = LxPalette.of(context);
    return Focus(
      onKeyEvent: this.onKey,
      child: Listener(
        onPointerDown: this.onPointerDown,
        child: TextField(
          // An incognito chat's undo history goes with it.
          key: ValueKey(this._incognito?.chat),
          controller: this.controller,
          focusNode: this.focusNode,
          autofocus: this.widget.autofocus,
          onChanged: this.onTyped,
          inputFormatters: [OverCapPaste(this.pasteAsFile)],
          minLines: 1,
          maxLines: 10,
          keyboardType: TextInputType.multiline,
          textInputAction: TextInputAction.newline,
          textCapitalization: TextCapitalization.sentences,
          enableIMEPersonalizedLearning: this._incognito == null,
          style: context.fonts.fontBody.copyWith(
            color: p.foreground,
            height: compact ? kTextHeightNone : null,
          ),
          decoration: InputDecoration(
            hintText: hint,
            hintMaxLines: compact ? 1 : null,
            maintainHintSize: false,
            filled: false,
            border: InputBorder.none,
            enabledBorder: InputBorder.none,
            focusedBorder: InputBorder.none,
            contentPadding: compact
                ? EdgeInsets.zero
                : const EdgeInsets.only(top: Space.s300, bottom: Space.s100),
          ),
        ),
      ),
    );
  }

  /// The model and effort menus below the draft.
  Widget pickers({required bool compact}) {
    final store = this.widget.store;
    final id = this.widget.chat;
    final model = store.modelOf(id);
    final chat = this.openChat;
    final pending = this.pendingModel;
    final home = store.destination(id);
    final options = store.modelOptions;
    final privacy = store.privacyControls;
    final prefs = store.settings.value?.privacy;
    final hold = this.hold;
    final switching = pending != null;
    final chooseTee =
        !switching && (hold == SendHold.unknown || hold == SendHold.model);
    Widget modelPicker(PickPlacement placement) => switch (chat) {
      rs.ChatView(:final id, modelChoices: final choices)
          when choices.isNotEmpty =>
        ChatModelPicker(
          placement: placement,
          options: choices,
          models: store.models.value,
          model: pending ?? chat.model,
          teeOnly: prefs?.inForce.teeOnly ?? false,
          chooseTee: chooseTee,
          switching: switching,
          onSelected: (pick) => unawaited(this.chooseModel(id, pick)),
        ),
      _ => ModelPicker(
        placement: placement,
        model: pending ?? model,
        name: store.modelName(pending ?? model),
        showRelativePrice: false,
        teeOnly: teeRequired(home, prefs),
        chooseTee: chooseTee,
        switching: switching,
        options: options,
        home: home,
        chatLevel: chat?.level,
        onSelected: (pick) => this.pickModel(
          pick,
          id,
          free: options.free,
          privacy: privacy,
          seen: chat?.modelSelectionSeen,
        ),
      ),
    };
    final efforts = store.effortsOf(model, home);
    Widget effortPicker(PickPlacement placement) => EffortPicker(
      placement: placement,
      efforts: efforts,
      effort: store.effortOf(id),
      waits: store.effortWaits(id),
      onSelected: (pick) => this.pickEffort(pick, id),
    );
    return LayoutBuilder(
      builder: (context, room) {
        if (isDesktop) {
          return OverflowBar(
            overflowAlignment: OverflowBarAlignment.start,
            children: [
              modelPicker(PickPlacement.regular),
              effortPicker(PickPlacement.regular),
            ],
          );
        }
        if (compact) {
          return Row(
            children: [
              Flexible(child: modelPicker(PickPlacement.compact)),
              if (efforts.isNotEmpty)
                Flexible(child: effortPicker(PickPlacement.compact)),
            ],
          );
        }
        final scale = MediaQuery.textScalerOf(context).scale(Fonts.size100);
        // Leave room for a useful model name beside the effort.
        if (room.maxWidth >= 240 && scale <= Fonts.size100) {
          return Row(
            children: [
              Flexible(child: modelPicker(PickPlacement.inline)),
              effortPicker(PickPlacement.inline),
            ],
          );
        }
        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            modelPicker(PickPlacement.top),
            effortPicker(PickPlacement.bottom),
          ],
        );
      },
    );
  }
}

/// A file in the composer: its name and size, a spinner while it uploads or
/// why it failed, and buttons that try a failed one again and remove it.
class _FileChip extends StatelessWidget {
  const _FileChip({
    required this.file,
    required this.onRetry,
    required this.onRemove,
  });

  final ComposerFile file;

  /// Uploads it again; none unless it failed.
  final VoidCallback? onRetry;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final actionStyle = isDesktop
        ? const ButtonStyle(visualDensity: VisualDensity.compact)
        : phoneIconTarget;
    final small = context.fonts.fontUI.copyWith(fontSize: Fonts.size100);
    final (
      Widget leading,
      String detail,
      Color color,
    ) = switch (this.file.state) {
      UploadingFile() => (
        const Spinner(),
        formatBytes(this.file.size),
        p.fgSecondary,
      ),
      AttachedFile() => (
        Icon(
          this.file.isImage ? LxIcons.image : LxIcons.file,
          size: 18,
          color: p.fgSecondary,
        ),
        formatBytes(this.file.size),
        p.fgSecondary,
      ),
      FailedFile(:final why) => (
        Icon(LxIcons.error, size: 18, color: p.error, fill: 1),
        why,
        p.error,
      ),
    };
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 320),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: p.sunken,
          borderRadius: BorderRadius.circular(LxRadius.r300),
        ),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(
            Space.s300,
            Space.s100,
            Space.s100,
            Space.s100,
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              leading,
              const SizedBox(width: Space.s200),
              Flexible(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      this.file.name,
                      overflow: TextOverflow.ellipsis,
                      style: context.fonts.fontUI.copyWith(
                        color: p.foreground,
                        fontSize: Fonts.size200,
                      ),
                    ),
                    Text(detail, style: small.copyWith(color: color)),
                  ],
                ),
              ),
              if (this.onRetry case final onRetry?)
                IconButton(
                  tooltip: "Try ${this.file.name} again",
                  onPressed: onRetry,
                  iconSize: 16,
                  style: actionStyle,
                  color: p.fgSecondary,
                  icon: const Icon(LxIcons.regenerate),
                ),
              IconButton(
                tooltip: "Remove ${this.file.name}",
                onPressed: this.onRemove,
                iconSize: 16,
                style: actionStyle,
                color: p.fgSecondary,
                icon: const Icon(LxIcons.close),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// A picture in the composer, cropped to a square tile, with a spinner over
/// it while it uploads and a button that removes it. A picture that can't
/// be drawn shows as its file's chip.
class _PictureTile extends StatelessWidget {
  const _PictureTile({
    required this.file,
    required this.image,
    required this.chip,
    required this.onRemove,
  });

  /// In logical pixels.
  static const double side = 56;

  /// The remove button's side, and how far its tap target reaches past it.
  static const double _remove = 22;
  static const double _reach = (kMinInteractiveDimension - _remove) / 2;

  final ComposerFile file;
  final ImageProvider image;
  final Widget chip;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Image(
      image: this.image,
      width: side,
      height: side,
      fit: BoxFit.cover,
      semanticLabel: this.file.name,
      frameBuilder: (context, picture, frame, _) => SizedBox.square(
        dimension: side,
        child: Stack(
          children: [
            Positioned.fill(
              child: ClipRRect(
                borderRadius: BorderRadius.circular(LxRadius.r300),
                child: frame == null ? ColoredBox(color: p.sunken) : picture,
              ),
            ),
            if (this.file.state is UploadingFile)
              const Positioned.fill(
                child: Center(child: Spinner(label: "Uploading")),
              ),
            // Its tap target, of the size Material asks for, reaches past the
            // tile's corner, so only the part over the tile takes a tap.
            Positioned(
              top: Space.s100 / 2 - _reach,
              right: Space.s100 / 2 - _reach,
              child: IconButton.filled(
                tooltip: "Remove ${this.file.name}",
                onPressed: this.onRemove,
                iconSize: 14,
                style: IconButton.styleFrom(
                  backgroundColor: Colors.black54,
                  foregroundColor: Colors.white,
                  fixedSize: const Size.square(_remove),
                  minimumSize: const Size.square(_remove),
                  padding: EdgeInsets.zero,
                  tapTargetSize: MaterialTapTargetSize.padded,
                ),
                icon: const Icon(LxIcons.close),
              ),
            ),
          ],
        ),
      ),
      errorBuilder: (_, _, _) => this.chip,
    );
  }
}

/// Send, or stop while a turn runs.
class _ComposerButton extends StatelessWidget {
  const _ComposerButton({
    required this.stops,
    required this.muted,
    required this.enabled,
    required this.onPressed,
  });

  final bool stops;

  /// Outlined, as Stop is while the run waits for the user.
  final bool muted;
  final bool enabled;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final shortcut = SendKey.at(
      context,
    ).label(enter: isApple ? "Return" : "Enter");
    return IconButton.filled(
      tooltip: this.stops
          ? (isDesktop ? "Stop (Esc)" : "Stop")
          : (isDesktop ? "Send ($shortcut)" : "Send"),
      onPressed: this.enabled ? this.onPressed : null,
      style: IconButton.styleFrom(
        backgroundColor: this.muted ? Colors.transparent : p.foreground,
        foregroundColor: this.muted ? p.foreground : p.background,
        side: this.muted ? BorderSide(color: p.border, width: 1.5) : null,
        disabledBackgroundColor: p.border,
        disabledForegroundColor: p.fgTertiary,
        fixedSize: const Size.square(38),
        minimumSize: const Size.square(38),
      ),
      icon: Icon(
        this.stops ? LxIcons.stop : LxIcons.send,
        size: 20,
        fill: 1,
        weight: context.fonts.sendIconWeight,
      ),
    );
  }
}
