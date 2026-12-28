// Uploads to and downloads from a home's computer, each piece a call of the
// client's. Uploads go one after another, as do downloads, each with its
// progress and a cancel. The store holds them, so they go on whichever page
// shows, and fail as the home's session ends. An upload reads its file a
// piece at a time, and a download writes each range to disk as it arrives,
// so neither holds a whole file.

import 'dart:async' show StreamController, unawaited;
import 'dart:io' show Directory, File, FileSystemException, IOSink;
import 'dart:math' show min;
import 'dart:typed_data' show BytesBuilder;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show AppClientInterface, FailedCallException, FileRange, FileWritten;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show FileEntryView, FileKind, TrashEntryView;
import 'package:file_selector/file_selector.dart' show XFile, getSaveLocation;
import 'package:flutter/foundation.dart';
import 'package:lexe_bot/files.dart'
    show baseName, childPath, parentPath, safeFileName, safePdfName;
import 'package:lexe_bot/widget/components.dart' show isDesktop;
import 'package:path_provider/path_provider.dart' show getTemporaryDirectory;
import 'package:share_plus/share_plus.dart' show ShareParams, SharePlus;
import 'package:url_launcher/url_launcher.dart' as url_launcher;

/// The most of a file one call moves: the core's `MAX_FILE_CHUNK_LEN`.
const int filePiece = 1024 * 1024;

/// The client's calls on a home's files, which answer their caller alone.
/// Each but [cancelUpload] throws a [FailedCallException] with why it
/// failed.
abstract interface class FileCalls {
  Future<FileRange> readFileRange({
    required String home,
    required String path,
    required int offset,
    required int len,
  });

  Future<FileWritten> writeFile({
    required String home,
    required String path,
    required String? upload,
    required int offset,
    required Uint8List data,
    required bool last,
    required bool replace,
  });

  void cancelUpload({required String home, required String upload});

  Future<void> makeFolder({required String home, required String path});

  Future<void> renameFile({
    required String home,
    required String from,
    required String to,
  });

  Future<void> removeFile({
    required String home,
    required String path,
    required bool recursive,
  });

  /// Moves what is at `path` to the home's Trash, giving its entry there.
  Future<TrashEntryView> trashFile({
    required String home,
    required String path,
  });

  /// Puts entry `id` of the home's Trash back, giving where it went.
  Future<String> restoreTrash({required String home, required String id});

  Future<void> deleteTrash({required String home, required String id});

  Future<void> emptyTrash({required String home});
}

/// [FileCalls] made of `client`.
class ClientFileCalls implements FileCalls {
  const ClientFileCalls(this.client);

  final AppClientInterface client;

  @override
  Future<FileRange> readFileRange({
    required String home,
    required String path,
    required int offset,
    required int len,
  }) => this.client.readFileRange(
    home: home,
    path: path,
    offset: offset,
    len: len,
  );

  @override
  Future<FileWritten> writeFile({
    required String home,
    required String path,
    required String? upload,
    required int offset,
    required Uint8List data,
    required bool last,
    required bool replace,
  }) => this.client.writeFile(
    home: home,
    path: path,
    upload: upload,
    offset: offset,
    data: data,
    last: last,
    replace: replace,
  );

  @override
  void cancelUpload({required String home, required String upload}) =>
      this.client.cancelUpload(home: home, upload: upload);

  @override
  Future<void> makeFolder({required String home, required String path}) =>
      this.client.makeFolder(home: home, path: path);

  @override
  Future<void> renameFile({
    required String home,
    required String from,
    required String to,
  }) => this.client.renameFile(home: home, from: from, to: to);

  @override
  Future<void> removeFile({
    required String home,
    required String path,
    required bool recursive,
  }) => this.client.removeFile(home: home, path: path, recursive: recursive);

  @override
  Future<TrashEntryView> trashFile({
    required String home,
    required String path,
  }) async => (await this.client.trashFile(home: home, path: path)).entry;

  @override
  Future<String> restoreTrash({required String home, required String id}) =>
      this.client.restoreTrash(home: home, id: id);

  @override
  Future<void> deleteTrash({required String home, required String id}) =>
      this.client.deleteTrash(home: home, id: id);

  @override
  Future<void> emptyTrash({required String home}) =>
      this.client.emptyTrash(home: home);
}

/// Writes `data` to the file at `path` on `home`, a piece at a time, over the
/// file that is there if `replace`. A home that has gathered part of it is
/// told to drop that where a piece fails. Throws as [FileCalls.writeFile]
/// does.
Future<void> writeBytes(
  FileCalls calls, {
  required String home,
  required String path,
  required Uint8List data,
  required bool replace,
}) async {
  String? upload;
  var done = 0;
  try {
    do {
      final end = min(done + filePiece, data.length);
      final written = await calls.writeFile(
        home: home,
        path: path,
        upload: upload,
        offset: done,
        data: Uint8List.sublistView(data, done, end),
        last: end == data.length,
        replace: replace,
      );
      upload = written.upload;
      done = written.taken;
    } while (done < data.length);
  } on Object {
    // A piece that failed on this side, unanswered or cut off, may have
    // reached the home, which then keeps what it gathered until the upload
    // idles out, unless told now.
    if (upload != null) calls.cancelUpload(home: home, upload: upload);
    rethrow;
  }
}

/// Where this device puts a file downloaded from a home.
abstract interface class Saver {
  /// Where the file `name` is written as it downloads; none if the user
  /// chose nowhere.
  Future<String?> place(String name);

  /// Whether a download stays where [place] put it, for the user to open:
  /// a desktop's, which the user chose. Otherwise [handOver] gives it on.
  bool get keeps;

  /// Gives on the file downloaded whole at `path`, as to the share sheet.
  Future<void> handOver(String path);

  /// Where the PDF `name` is written to open in the system's viewer: a
  /// folder of its own, under a name made safe.
  Future<String> previewPlace(String name);
}

/// Where downloads go on this platform: on a desktop, where the user chooses
/// in the save dialog; on a phone, a file of the app's own until the share
/// sheet takes it, where the user saves it, opens it in another app, or
/// sends it.
class PlatformSaver implements Saver {
  const PlatformSaver();

  /// Whether this run of the app has cleared the downloads of earlier runs,
  /// which the share sheet has had.
  static bool _cleared = false;

  @override
  bool get keeps => isDesktop;

  @override
  Future<String?> place(String name) async {
    // A desktop's save dialog has the user name the file. A phone's is
    // named here, and its name, which a home may give, is made safe.
    if (isDesktop) return (await getSaveLocation(suggestedName: name))?.path;
    final temporary = await getTemporaryDirectory();
    final downloads = Directory("${temporary.path}/downloads");
    if (!PlatformSaver._cleared && await downloads.exists()) {
      await downloads.delete(recursive: true);
    }
    PlatformSaver._cleared = true;
    // A folder of its own, as the file keeps its name.
    await downloads.create(recursive: true);
    final folder = await downloads.createTemp();
    return "${folder.path}/${safeFileName(name)}";
  }

  @override
  Future<void> handOver(String path) async {
    await SharePlus.instance.share(ShareParams(files: [XFile(path)]));
  }

  /// The PDFs opened in the system's viewer. It never says when it is done
  /// with one, so they stay until the app next starts and deletes them.
  static Future<Directory> previews() async =>
      Directory("${(await getTemporaryDirectory()).path}/previews");

  /// Deletes the PDFs earlier runs opened in the system's viewer.
  static Future<void> clearPreviews() async {
    final previews = await PlatformSaver.previews();
    try {
      await previews.delete(recursive: true);
    } on FileSystemException {
      // None yet, or one that wouldn't go, which the next start tries
      // again. Uncaught, its path, which may name a PDF, would be logged.
    }
  }

  @override
  Future<String> previewPlace(String name) async {
    final previews = await PlatformSaver.previews();
    await previews.create(recursive: true);
    final folder = await previews.createTemp();
    return "${folder.path}/${safePdfName(name)}";
  }
}

/// Opens `data`, the PDF `name` read whole, in the system's viewer, from a
/// file where `saver` places it. Returns why not, if it couldn't.
Future<String?> openPdf(Saver saver, String name, Uint8List data) async {
  try {
    final to = await saver.previewPlace(name);
    await File(to).writeAsBytes(data, flush: true);
    if (await url_launcher.launchUrl(Uri.file(to))) return null;
    return "No app on this device opens PDFs.";
  } on FileSystemException catch (e) {
    return "$name couldn't be opened. Reason: "
        "${e.osError?.message ?? e.message}";
  }
}

/// Saves `data`, a file made on this device such as a chat's export, as the
/// file `name` where `saver` places it, then gives it on unless the saver
/// keeps it. Nothing if the user chose nowhere. Unlike a download, it is no
/// [Transfer], so the transfers don't list it.
Future<void> saveFile(Saver saver, String name, Uint8List data) async {
  final to = await saver.place(name);
  if (to == null) return;
  await File(to).writeAsBytes(data, flush: true);
  if (!saver.keeps) await saver.handOver(to);
}

/// An upload or a download.
sealed class Transfer {
  Transfer._({
    required this.id,
    required this.home,
    required this.path,
    required this.size,
    required this.state,
  });

  final int id;
  final String home;

  /// The file's path on the home.
  final String path;

  /// In bytes: a download's as its file last said.
  int size;

  /// The bytes moved so far.
  int done = 0;
  TransferState state;

  /// The path's last part.
  String get name => baseName(this.path);
}

/// An upload of `file`.
final class Upload extends Transfer {
  Upload._({
    required super.id,
    required super.home,
    required super.path,
    required super.size,
    required super.state,
    required this.file,
  }) : super._();

  final XFile file;

  /// It replaces the file of its name, as the user said.
  bool replace = false;
}

/// A download, written to `to` on this device as it arrives.
final class Download extends Transfer {
  Download._({
    required super.id,
    required super.home,
    required super.path,
    required super.size,
    required this.to,
    required this.data,
  }) : super._(state: const WaitingTransfer());

  final String to;

  /// The whole file, if its home gave it already; else it's read by ranges.
  final Uint8List? data;
}

/// Where a transfer is.
sealed class TransferState {
  const TransferState();
}

final class WaitingTransfer extends TransferState {
  const WaitingTransfer();
}

/// An upload whose name is taken, until the user says to replace it or not.
final class AskingTransfer extends TransferState {
  const AskingTransfer();
}

final class MovingTransfer extends TransferState {
  const MovingTransfer();
}

/// A cancel asked while a piece moves, which ends it after.
final class CancellingTransfer extends TransferState {
  const CancellingTransfer();
}

/// A download saved where the user chose, for them to open.
final class SavedTransfer extends TransferState {
  const SavedTransfer();
}

final class FailedTransfer extends TransferState {
  const FailedTransfer(this.why);

  final String why;
}

/// A file's size changed as it was read.
final class FileChanged implements Exception {
  const FileChanged();
}

/// A file is over the limit it was read with.
final class FileTooLarge implements Exception {
  const FileTooLarge();
}

/// The transfers under way, waiting, failed or saved, in the order asked.
/// It notifies its listeners as any of them changes.
class Transfers extends ChangeNotifier {
  Transfers(this.calls, this.saver);

  final FileCalls calls;
  final Saver saver;

  final List<Transfer> _all = [];
  final StreamController<({String home, String folder})> _uploaded =
      StreamController.broadcast();
  int _nextId = 0;
  bool _disposed = false;

  List<Transfer> get all => List.unmodifiable(this._all);

  /// The folder of each upload done, for a page that shows it to list it
  /// again.
  Stream<({String home, String folder})> get uploaded => this._uploaded.stream;

  /// Uploads `chosen` into `folder` on `home`, one after another, asking
  /// first to replace a file of the same name of those in `taken`, the
  /// folder's entries.
  Future<void> upload(
    String home,
    String folder,
    List<XFile> chosen,
    List<FileEntryView> taken,
  ) async {
    final sizes = [for (final file in chosen) await _sizeOf(file)];
    for (final (i, file) in chosen.indexed) {
      final name = file.name;
      final there = taken.where((entry) => entry.name == name).firstOrNull;
      this._all.add(
        Upload._(
          id: this._nextId++,
          home: home,
          path: childPath(folder, name),
          size: sizes[i] ?? 0,
          file: file,
          state: switch ((sizes[i], there?.kind)) {
            (null, _) => const FailedTransfer(_Unreadable.why),
            (_, null) => const WaitingTransfer(),
            (_, FileKind.file) => const AskingTransfer(),
            _ => FailedTransfer("$name is already in this folder."),
          },
        ),
      );
    }
    this._changed();
    this._next<Upload>();
  }

  /// Downloads the file at `path` on `home`, of `size` bytes, to where the
  /// [saver] places it, unless the user chose nowhere: from `data`, the
  /// whole file, if its home gave it already, else by ranges.
  Future<void> download(
    String home,
    String path,
    int size, {
    Uint8List? data,
  }) async {
    final to = await this.saver.place(baseName(path));
    if (to == null || this._disposed) return;
    this._all.add(
      Download._(
        id: this._nextId++,
        home: home,
        path: path,
        size: size,
        to: to,
        data: data,
      ),
    );
    this._changed();
    this._next<Download>();
  }

  /// The user said to replace the file upload `id`'s name takes, or not.
  void answer(int id, {required bool replace}) {
    final found = this._find(id);
    if (found is! Upload || found.state is! AskingTransfer) return;
    if (!replace) return this._drop(id);
    found.replace = true;
    found.state = const WaitingTransfer();
    this._changed();
    this._next<Upload>();
  }

  /// Cancels transfer `id`, at once unless a piece of it moves, after which
  /// it ends; a failed or saved one goes.
  void cancel(int id) {
    final found = this._find(id);
    switch (found?.state) {
      case MovingTransfer():
        found!.state = const CancellingTransfer();
        this._changed();
      case CancellingTransfer() || null:
        break;
      case _:
        this._drop(id);
    }
  }

  @override
  void dispose() {
    this._disposed = true;
    unawaited(this._uploaded.close());
    super.dispose();
  }

  /// Starts the next waiting transfer of type `T`, unless one moves.
  void _next<T extends Transfer>() {
    final ofType = this._all.whereType<T>();
    final moving = ofType.any(
      (t) => t.state is MovingTransfer || t.state is CancellingTransfer,
    );
    final waiting = ofType.where((t) => t.state is WaitingTransfer).firstOrNull;
    if (moving || waiting == null || this._disposed) return;
    waiting.state = const MovingTransfer();
    this._changed();
    final moved = switch (waiting) {
      Upload() => this._send(waiting),
      Download() => this._receive(waiting),
    };
    unawaited(moved.whenComplete(this._next<T>));
  }

  /// Uploads `upload`'s file, a piece at a time.
  Future<void> _send(Upload upload) async {
    final Upload(:id, :home, :path, :file, :size, :replace) = upload;
    String? started;
    try {
      do {
        final end = min(upload.done + filePiece, size);
        final data = await _readPiece(file, upload.done, end);
        final last = end == size;
        final written = await this.calls.writeFile(
          home: home,
          path: path,
          upload: started,
          offset: upload.done,
          data: data,
          last: last,
          replace: replace,
        );
        started = written.upload;
        upload.done = written.taken;
        this._changed();
        if (upload.state is CancellingTransfer && !last) {
          this.calls.cancelUpload(home: home, upload: written.upload);
          return this._drop(id);
        }
      } while (upload.done < size);
      this._drop(id);
      if (!this._disposed) {
        this._uploaded.add((home: home, folder: parentPath(path)));
      }
    } on Object catch (e) {
      // A piece that failed on this side, unanswered or cut off, may have
      // reached the home, which then keeps what it gathered until the upload
      // idles out, unless told now.
      if (started != null) {
        this.calls.cancelUpload(home: home, upload: started);
      }
      this._fail(upload, e);
    }
  }

  /// Downloads `download`'s file to its place, at once or a range at a
  /// time, then keeps it there or gives it on. What was written of a file
  /// not read whole is no use to anyone, so it is deleted before the
  /// download reads as failed or gone.
  Future<void> _receive(Download download) async {
    final Download(:id, :home, :path, :to, :data) = download;
    final sink = File(to).openWrite();
    var whole = false;
    try {
      final bool read;
      if (data != null) {
        sink.add(data);
        read = true;
      } else {
        read = await readByRanges(
          this.calls,
          home,
          path,
          write: (data) async {
            sink.add(data);
            await sink.flush();
          },
          progress: (done, size) {
            download.done = done;
            download.size = size;
            this._changed();
          },
          stopped: () => download.state is CancellingTransfer,
        );
      }
      await sink.close();
      whole = read;
      if (!read) {
        await _closeAndDelete(sink, to);
        return this._drop(id);
      }
      if (!this.saver.keeps) {
        await this.saver.handOver(to);
        return this._drop(id);
      }
      download.state = const SavedTransfer();
      this._changed();
    } on Object catch (e) {
      if (!whole) await _closeAndDelete(sink, to);
      this._fail(download, e);
    }
  }

  /// `transfer` failed with `e`, which says why, unless it was cancelled.
  void _fail(Transfer transfer, Object e) {
    if (transfer.state is CancellingTransfer) return this._drop(transfer.id);
    final name = transfer.name;
    transfer.state = FailedTransfer(switch (e) {
      FileChanged() => "$name changed while it was downloading.",
      FailedCallException(:final error) => error.message,
      _Unreadable() => _Unreadable.why,
      FileSystemException(:final osError, :final message) =>
        "$name couldn't be saved. Reason: ${osError?.message ?? message}",
      _ => "$name couldn't be transferred. Reason: $e",
    });
    this._changed();
  }

  Transfer? _find(int id) =>
      this._all.where((transfer) => transfer.id == id).firstOrNull;

  /// Forgets transfer `id`.
  void _drop(int id) {
    this._all.removeWhere((transfer) => transfer.id == id);
    this._changed();
  }

  void _changed() {
    if (!this._disposed) this.notifyListeners();
  }
}

/// Reads the file at `path` on `home` by ranges, from its start, giving each
/// to `write` in order: `progress` hears each range's end and the file's
/// size, and `stopped` is asked after each whether to stop. Gives whether
/// it read the whole file. It throws [FileChanged] if the file's size
/// changes meanwhile, [FileTooLarge] past `limit`, if given, and a
/// [FailedCallException] as a call fails.
Future<bool> readByRanges(
  FileCalls calls,
  String home,
  String path, {
  required Future<void> Function(Uint8List data) write,
  int? limit,
  void Function(int done, int size)? progress,
  bool Function()? stopped,
}) async {
  var offset = 0;
  int? size;
  do {
    final range = await calls.readFileRange(
      home: home,
      path: path,
      offset: offset,
      len: filePiece,
    );
    if (size != null && range.size != size) throw const FileChanged();
    size = range.size;
    if (limit != null && size > limit) throw const FileTooLarge();
    await write(range.data);
    offset += range.data.length;
    // A range short of the size the file says it has, as one cut meanwhile.
    if (range.data.isEmpty && offset < size) throw const FileChanged();
    progress?.call(offset, size);
    if (stopped?.call() ?? false) return false;
  } while (offset < size);
  return true;
}

/// A picked file couldn't be read.
final class _Unreadable implements Exception {
  const _Unreadable();

  static const why = "This file couldn't be read.";
}

/// The size of `file`, none if it can't be read, as when it's gone since it
/// was picked.
Future<int?> _sizeOf(XFile file) async {
  try {
    return await file.length();
  } on Exception {
    return null;
  }
}

/// The bytes from `start` to `end` of `file`, read from disk where it is
/// there. A file cut short since it was picked can't be read.
Future<Uint8List> _readPiece(XFile file, int start, int end) async {
  final piece = BytesBuilder(copy: false);
  try {
    await file.openRead(start, end).forEach(piece.add);
  } on Exception {
    throw const _Unreadable();
  }
  if (piece.length != end - start) throw const _Unreadable();
  return piece.takeBytes();
}

Future<void> _closeAndDelete(IOSink sink, String path) async {
  try {
    await sink.close();
  } on Exception {
    // Closing a sink whose write failed fails again.
  }
  try {
    await File(path).delete();
  } on FileSystemException {
    // Nothing was written.
  }
}
