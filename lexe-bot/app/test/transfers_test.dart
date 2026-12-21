// Uploads and downloads of "Cloud"'s files on the fake: a piece at a time,
// with progress, a cancel, the question before a file is replaced, a piece
// that fails, and a file that changes as it downloads.

import 'dart:async' show Completer;
import 'dart:io' show Directory, File, FileSystemEntity;
import 'dart:typed_data' show BytesBuilder, Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart' show FileRange, FileWritten;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        FileEntryView,
        HomeKind,
        HomeView,
        ListFilesIntent,
        ListedFolderState,
        OnlineHomeState,
        TrashEntryView;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/transfers.dart'
    show
        AskingTransfer,
        CancellingTransfer,
        FailedTransfer,
        FileCalls,
        FileChanged,
        MovingTransfer,
        SavedTransfer,
        Transfer,
        Transfers,
        filePiece,
        readByRanges;

import 'fake.dart';

void main() {
  HomeView? cloud(ClientStore store) =>
      store.homes.value.where((h) => h.kind == HomeKind.cloud).firstOrNull;

  /// The fake in `scenario`, once "Cloud"'s session is open and takes the
  /// calls on files.
  Future<(ClientStore, String)> start({
    FileCalls Function(FileCalls fake)? fileCalls,
    TestSaver? saver,
  }) async {
    final store = startFake(
      "connections_none",
      fileCalls: fileCalls,
      saver: saver ?? TestSaver(),
    );
    await until(() {
      final home = cloud(store);
      return home != null &&
          home.state is OnlineHomeState &&
          home.files.changesFiles;
    });
    return (store, cloud(store)!.id);
  }

  /// The entries of `folder` on `home`, listed anew.
  Future<List<FileEntryView>> list(
    ClientStore store,
    String home,
    String folder,
  ) async {
    store.dispatch(ListFilesIntent(home: home, path: folder));
    // Each listing starts as loading, so a listing done is the new one.
    await until(() => cloud(store)?.files.folder?.state is! ListedFolderState);
    await until(() => cloud(store)?.files.folder?.state is ListedFolderState);
    return (cloud(store)!.files.folder!.state as ListedFolderState).entries;
  }

  /// The whole file at `path` on `home`.
  Future<Uint8List> read(ClientStore store, String home, String path) async {
    final read = BytesBuilder(copy: false);
    await readByRanges(
      store.fileCalls,
      home,
      path,
      write: (data) async => read.add(data),
    );
    return read.takeBytes();
  }

  /// A file of `size` bytes on disk, each the low byte of its offset.
  XFile onDisk(String name, int size) {
    final folder = Directory.systemTemp.createTempSync("uploads");
    addTearDown(() => folder.delete(recursive: true));
    // With the system's separators, after the last of which `XFile` finds
    // the name.
    final file = File.fromUri(folder.uri.resolve(name))
      ..writeAsBytesSync([for (var at = 0; at < size; at++) at % 256]);
    return XFile(file.path);
  }

  Transfer only(Transfers transfers) => transfers.all.single;

  /// What `saver`'s folder holds at the first change to `transfers` after
  /// which `done` holds, as a person would see it then.
  Future<List<FileSystemEntity>> heldOnce(
    Transfers transfers,
    TestSaver saver,
    bool Function() done,
  ) {
    final held = Completer<List<FileSystemEntity>>();
    void changed() {
      if (!done()) return;
      transfers.removeListener(changed);
      held.complete(saver.folder.listSync());
    }

    transfers.addListener(changed);
    return held.future;
  }

  group("an upload", () {
    test(
      "goes in pieces of a MiB, with its progress, then is listed",
      () async {
        final (store, home) = await start();
        final transfers = store.transfers;
        final size = 2 * filePiece + 1000;
        final progress = <int>[];
        transfers.addListener(() {
          if (transfers.all.firstOrNull case final moving?
              when moving.state is MovingTransfer) {
            if (progress.lastOrNull != moving.done) progress.add(moving.done);
          }
        });
        final uploaded = transfers.uploaded.first;

        await transfers.upload(home, "notes/drafts", [
          onDisk("plan.bin", size),
        ], const []);
        expect((await uploaded).folder, "notes/drafts");
        expect(progress, [0, filePiece, 2 * filePiece, size]);
        expect(transfers.all, isEmpty);

        final entries = await list(store, home, "notes/drafts");
        expect(entries.single.name, "plan.bin");
        expect(entries.single.size, size);
        final data = await read(store, home, "notes/drafts/plan.bin");
        expect(data, [for (var at = 0; at < size; at++) at % 256]);
      },
    );

    test("cancelled mid-way ends after its piece, and is gone", () async {
      late final _Calls calls;
      final (store, home) = await start(
        fileCalls: (fake) => calls = _Calls(fake),
      );
      final transfers = store.transfers;
      await transfers.upload(home, "notes/drafts", [
        onDisk("plan.bin", 3 * filePiece),
      ], const []);
      await until(() => only(transfers).done == filePiece);

      transfers.cancel(only(transfers).id);
      expect(only(transfers).state, isA<CancellingTransfer>());
      await until(() => transfers.all.isEmpty);
      expect(calls.cancelled, hasLength(1));
    });

    test("asks before it replaces a file, and skips it if told", () async {
      final (store, home) = await start();
      final transfers = store.transfers;
      final taken = await list(store, home, "");
      final before = await read(store, home, "data.csv");

      await transfers.upload(home, "", [onDisk("data.csv", 10)], taken);
      expect(only(transfers).state, isA<AskingTransfer>());
      transfers.answer(only(transfers).id, replace: false);
      expect(transfers.all, isEmpty);
      expect(await read(store, home, "data.csv"), before);
    });

    test("asks before it replaces a file, and replaces it if told", () async {
      final (store, home) = await start();
      final transfers = store.transfers;
      final taken = await list(store, home, "");

      await transfers.upload(home, "", [onDisk("data.csv", 10)], taken);
      expect(only(transfers).state, isA<AskingTransfer>());
      final uploaded = transfers.uploaded.first;
      transfers.answer(only(transfers).id, replace: true);
      await uploaded;
      expect(await read(store, home, "data.csv"), [
        for (var at = 0; at < 10; at++) at,
      ]);
    });

    test("can't take a folder's name", () async {
      final (store, home) = await start();
      final transfers = store.transfers;
      final taken = await list(store, home, "");

      await transfers.upload(home, "", [onDisk("notes", 10)], taken);
      final state = only(transfers).state as FailedTransfer;
      expect(state.why, "notes is already in this folder.");
      transfers.cancel(only(transfers).id);
      expect(transfers.all, isEmpty);
    });

    test("of a file that can't be read fails alone", () async {
      final (store, home) = await start();
      final transfers = store.transfers;
      final gone = onDisk("gone.txt", 10);
      File(gone.path).deleteSync();

      await transfers.upload(home, "notes/drafts", [
        onDisk("ok.txt", 10),
        gone,
        onDisk("later.txt", 10),
      ], const []);
      await until(() => transfers.all.length == 1);
      final state = only(transfers).state as FailedTransfer;
      expect(only(transfers).name, "gone.txt");
      expect(state.why, "This file couldn't be read.");
      final entries = await list(store, home, "notes/drafts");
      expect([
        for (final entry in entries) entry.name,
      ], unorderedEquals(["ok.txt", "later.txt"]));
    });

    test("fails with the home's words as a piece fails", () async {
      late final _Calls calls;
      final (store, home) = await start(
        fileCalls: (fake) => calls = _Calls(fake, breakSecond: true),
      );
      final transfers = store.transfers;
      await transfers.upload(home, "notes/drafts", [
        onDisk("plan.bin", 2 * filePiece),
      ], const []);
      await until(() => only(transfers).state is FailedTransfer);
      final state = only(transfers).state as FailedTransfer;
      expect(state.why, "This upload broke off. Try again.");
      expect(calls.cancelled, hasLength(1));
      expect(await list(store, home, "notes/drafts"), isEmpty);
    });

    test("into a folder the home refuses fails with its words", () async {
      final (store, home) = await start();
      final transfers = store.transfers;
      await transfers.upload(home, "private", [
        onDisk("plan.bin", 10),
      ], const []);
      await until(() => only(transfers).state is FailedTransfer);
      final state = only(transfers).state as FailedTransfer;
      expect(
        state.why,
        "This computer doesn't give lexe.bot permission to change this folder.",
      );
    });
  });

  group("a download", () {
    /// The bytes of the fake's `recording.wav`.
    final recording = [for (var at = 0; at < 3481600; at++) at % 251];

    test("goes by ranges, written to disk, and is kept there", () async {
      final saver = TestSaver();
      final (store, home) = await start(saver: saver);
      final transfers = store.transfers;
      final progress = <int>[];
      transfers.addListener(() {
        if (transfers.all.firstOrNull case final moving?
            when moving.state is MovingTransfer) {
          if (progress.lastOrNull != moving.done) progress.add(moving.done);
        }
      });

      await transfers.download(home, "recording.wav", 3481600);
      await until(() => only(transfers).state is SavedTransfer);
      expect(progress, [0, filePiece, 2 * filePiece, 3 * filePiece, 3481600]);
      final saved = File("${saver.folder.path}/recording.wav");
      expect(saved.readAsBytesSync(), recording);
      expect(saver.handedOver, isEmpty);
    });

    test("on a phone is handed over once whole", () async {
      final saver = TestSaver(keeps: false);
      final (store, home) = await start(saver: saver);
      final transfers = store.transfers;

      await transfers.download(home, "recording.wav", 3481600);
      await until(() => transfers.all.isEmpty);
      expect(File(saver.handedOver.single).readAsBytesSync(), recording);
    });

    test("fails, and leaves nothing, as its file changes size", () async {
      final saver = TestSaver();
      final (store, home) = await start(saver: saver);
      final transfers = store.transfers;
      final held = heldOnce(
        transfers,
        saver,
        () => transfers.all.firstOrNull?.state is FailedTransfer,
      );

      await transfers.download(home, "server.log", 2400000);
      await until(() => only(transfers).state is FailedTransfer);
      final state = only(transfers).state as FailedTransfer;
      expect(state.why, "server.log changed while it was downloading.");
      expect(await held, isEmpty);
    });

    test("cancelled mid-way leaves nothing", () async {
      final saver = TestSaver();
      final (store, home) = await start(saver: saver);
      final transfers = store.transfers;

      await transfers.download(home, "recording.wav", 3481600);
      await until(() => only(transfers).done >= filePiece);
      final held = heldOnce(transfers, saver, () => transfers.all.isEmpty);
      transfers.cancel(only(transfers).id);
      expect(await held, isEmpty);
    });

    test("of a file that changes size throws as it reads", () async {
      final (store, home) = await start();
      await expectLater(
        readByRanges(store.fileCalls, home, "server.log", write: (_) async {}),
        throwsA(isA<FileChanged>()),
      );
    });
  });
}

/// The fake's calls, but recording each cancel of an upload, which the
/// fake can't take while it holds its own lock. With `breakSecond`, an
/// upload's second piece goes at the wrong offset, as one gone astray, which
/// the home refuses.
class _Calls implements FileCalls {
  _Calls(this.fake, {this.breakSecond = false});

  final FileCalls fake;
  final bool breakSecond;

  /// Each upload cancelled, by its id.
  final List<String> cancelled = [];

  @override
  Future<FileWritten> writeFile({
    required String home,
    required String path,
    required String? upload,
    required int offset,
    required Uint8List data,
    required bool last,
    required bool replace,
  }) => this.fake.writeFile(
    home: home,
    path: path,
    upload: upload,
    offset: this.breakSecond && offset > 0 ? offset + 1 : offset,
    data: data,
    last: last,
    replace: replace,
  );

  @override
  Future<FileRange> readFileRange({
    required String home,
    required String path,
    required int offset,
    required int len,
  }) =>
      this.fake.readFileRange(home: home, path: path, offset: offset, len: len);

  @override
  void cancelUpload({required String home, required String upload}) =>
      this.cancelled.add(upload);

  @override
  Future<void> makeFolder({required String home, required String path}) =>
      this.fake.makeFolder(home: home, path: path);

  @override
  Future<void> renameFile({
    required String home,
    required String from,
    required String to,
  }) => this.fake.renameFile(home: home, from: from, to: to);

  @override
  Future<void> removeFile({
    required String home,
    required String path,
    required bool recursive,
  }) => this.fake.removeFile(home: home, path: path, recursive: recursive);

  @override
  Future<TrashEntryView> trashFile({
    required String home,
    required String path,
  }) => this.fake.trashFile(home: home, path: path);

  @override
  Future<String> restoreTrash({required String home, required String id}) =>
      this.fake.restoreTrash(home: home, id: id);

  @override
  Future<void> deleteTrash({required String home, required String id}) =>
      this.fake.deleteTrash(home: home, id: id);

  @override
  Future<void> emptyTrash({required String home}) =>
      this.fake.emptyTrash(home: home);
}
