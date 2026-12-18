// The Files page on the fake: each state of a home, "Cloud"'s folders and
// files, uploads, new folders, renames and deletions with their refusals, a
// file open as text, markdown or a picture, the copies this device keeps,
// and the system's back.

import 'dart:convert' show utf8;
import 'dart:io' show File;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ComputerView,
        CreditsView,
        FileEntryView,
        FileKind,
        FileState,
        FileView,
        FolderView,
        HomeFilesView,
        HomeKind,
        HomeView,
        HomesUpdate,
        ListedFolderState,
        OnlineHomeState,
        ReadFileIntent,
        TextFileState,
        TooLargeFileState,
        WakeStep,
        WakingHomeState,
        WhyOut;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart' show SvgPicture;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/files.dart'
    show copyNotice, filesNotice, safeFileName, safePdfName;
import 'package:lexe_bot/route/files.dart' show FilesPage, openFilesPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxTheme;
import 'package:lexe_bot/transfers.dart' show SavedTransfer;
import 'package:lexe_bot/widget/composer.dart' show PickFiles;
import 'package:lexe_bot/widget/drop.dart' show DashedOutline, FileDrop;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'drops.dart';
import 'fake.dart';
import 'fixtures.dart';

void main() {
  HomeView? cloud(ClientStore store) =>
      store.homes.value.where((h) => h.kind == HomeKind.cloud).firstOrNull;

  /// The fake in `scenario`, once it has its homes and credit. It starts
  /// outside the test's fake clock, which would hold its replies.
  Future<ClientStore> start(
    WidgetTester tester,
    String scenario, {
    TestSaver? saver,
  }) async {
    final started = await tester.runAsync(() async {
      final store = startFake(scenario, saver: saver ?? TestSaver());
      await until(() => cloud(store) != null && store.readCredit != null);
      return store;
    });
    return started!;
  }

  /// Shows the Files page of `store`, tall enough for "Cloud"'s files.
  Future<void> show(
    WidgetTester tester,
    ClientStore store, {
    PickFiles? pickFiles,
  }) async {
    tester.view.physicalSize = const Size(390, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: pickFiles == null
            ? FilesPage(store: store)
            : FilesPage(store: store, pickFiles: pickFiles),
      ),
    );
  }

  /// Opens "Cloud"'s files, awake, once they're listed.
  Future<ClientStore> listed(
    WidgetTester tester, {
    PickFiles? pickFiles,
    TestSaver? saver,
  }) async {
    final store = await start(tester, "connections_none", saver: saver);
    await show(tester, store, pickFiles: pickFiles);
    await untilShown(tester, find.text("archive.zip"));
    return store;
  }

  /// The names "Cloud" listed last in the folder shown; none while it lists
  /// anew.
  List<String>? listedNames(ClientStore store) =>
      switch (cloud(store)?.files.folder?.state) {
        ListedFolderState(:final entries) => [
          for (final entry in entries) entry.name,
        ],
        _ => null,
      };

  /// Draws until "Cloud"'s folder is listed anew, then holds `done`.
  Future<void> untilListed(
    WidgetTester tester,
    ClientStore store,
    bool Function(List<String> names) done,
  ) => drawUntil(tester, () {
    final names = listedNames(store);
    return names != null && done(names);
  });

  /// The labels of the folder's entries, in order.
  List<String> entries(WidgetTester tester) => [
    for (final tile in tester.widgetList<ListTile>(find.byType(ListTile)))
      ((tile.title! as Text).data!),
  ];

  /// Picks home `name` in the app bar's picker.
  Future<void> pickHome(WidgetTester tester, String name) async {
    await tester.tap(find.byTooltip("Home"));
    // The menu's way in, past any spinner, which never settles: a frame to
    // start it, and one once it's done.
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text(name).last);
  }

  /// Picks `name` in the menu of entry `entry`.
  Future<void> menu(WidgetTester tester, String entry, String name) async {
    await tester.tap(find.byTooltip("More for $entry"));
    await tester.pumpAndSettle();
    await tester.tap(find.text(name).last);
    await tester.pumpAndSettle();
  }

  /// Writes `name` in the dialog that asks for one, and sends it with
  /// `action`.
  Future<void> name(WidgetTester tester, String name, String action) async {
    await tester.enterText(find.byType(TextField), name);
    await tester.tap(find.widgetWithText(FilledButton, action));
    await tester.pumpAndSettle();
  }

  Future<void> tapAndList(WidgetTester tester, String name, String then) async {
    await tester.tap(find.text(name));
    await tester.pump();
    await untilShown(tester, find.text(then));
  }

  group("a home's state", () {
    testWidgets("an awake home's folder: folders first, with sizes", (
      tester,
    ) async {
      await listed(tester);
      expect(entries(tester), [
        "companies",
        "notes",
        "private",
        "archive.zip",
        "data.csv",
        "heatmap.svg",
        "logo.png",
        "recording.wav",
        "server.log",
      ]);
      expect(find.text("180 B"), findsOneWidget);
      expect(find.text("3.5 MB"), findsOneWidget);
      expect(find.byTooltip("Upload"), findsOneWidget);
      expect(find.byTooltip("New folder"), findsOneWidget);
      expect(find.byTooltip("More for data.csv"), findsOneWidget);
    });

    testWidgets("an empty folder, one that holds more, and a link", (
      tester,
    ) async {
      await listed(tester);
      await tapAndList(tester, "notes", "summary.md");
      expect(find.text("Can't be opened here"), findsOneWidget);

      await tapAndList(tester, "drafts", "This folder is empty.");
      await tapAndList(tester, "notes", "daily");
      await tapAndList(
        tester,
        "daily",
        "This folder holds more files than shown here.",
      );
      expect(find.text("2026-11-17.md"), findsOneWidget);
    });

    testWidgets("a folder the home won't list says why, with Try again", (
      tester,
    ) async {
      await listed(tester);
      await tapAndList(
        tester,
        "private",
        "The computer doesn't let lexe.bot open this folder.",
      );
      expect(find.text("Try again"), findsOneWidget);
      expect(find.byTooltip("Upload"), findsNothing);
    });

    testWidgets("an asleep home stays asleep until woken", (tester) async {
      final store = await start(tester, "signed_in");
      await show(tester, store);
      await tester.pump();
      expect(
        find.text("Cloud is asleep. Wake it to see its files."),
        findsOneWidget,
      );
      expect(find.byTooltip("Refresh"), findsNothing);

      await tester.runAsync(
        () => Future<void>.delayed(const Duration(seconds: 1)),
      );
      expect(cloud(store)!.state, isA<AsleepHomeState>());

      await tester.tap(find.text("Wake now"));
      await tester.pump();
      await untilShown(tester, find.text("archive.zip"));
    });

    testWidgets("a machine home this device isn't paired with", (tester) async {
      final store = await start(tester, "signed_in");
      await show(tester, store);
      await pickHome(tester, "Work laptop");
      await tester.pumpAndSettle();
      expect(
        find.text("Pair this device with Work laptop to see its files."),
        findsOneWidget,
      );
      expect(find.text("Pair this device"), findsOneWidget);
    });

    testWidgets("a computer's shared folders, changed only where it may", (
      tester,
    ) async {
      final store = await start(tester, "sandbox_in_force");
      await show(tester, store);
      await pickHome(tester, "Work laptop");
      await tester.pump();
      await untilShown(tester, find.text("~/Documents"));
      expect(entries(tester), ["~/lexebot", "~/Documents"]);
      const words =
          "The folders this computer shares with the agent. To share "
          "another, run on it: lexebot folders add <folder>";
      expect(find.text(words), findsOneWidget);
      expect(find.byTooltip("More for ~/Documents"), findsNothing);

      // Shared to read only: a file's menu downloads it, and nothing more.
      await tapAndList(tester, "~/Documents", "acme");
      await tapAndList(tester, "acme", "brief.md");
      final crumb = find.widgetWithText(TextButton, "~/Documents");
      expect(crumb, findsOneWidget);
      expect(find.text(words), findsNothing);
      expect(find.byTooltip("Upload"), findsNothing);
      expect(find.byTooltip("New folder"), findsNothing);
      await tester.tap(find.byTooltip("More for brief.md"));
      await tester.pumpAndSettle();
      expect(find.text("Download"), findsOneWidget);
      expect(find.text("Rename"), findsNothing);
      await tester.tapAt(Offset.zero);
      await tester.pumpAndSettle();

      // Back goes up to the shared folder, then to the list of them.
      await tester.binding.handlePopRoute();
      await tester.pump();
      await untilShown(tester, find.text("data.csv"));
      await tester.binding.handlePopRoute();
      await tester.pump();
      await untilShown(tester, find.text(words));

      await tapAndList(tester, "~/lexebot", "todo.md");
      await untilShown(tester, find.byTooltip("Upload"));
      expect(find.byTooltip("New folder"), findsOneWidget);
    });

    testWidgets("a folder of 1,000 lays out only the entries in view", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      final entries = [
        for (var i = 1; i <= 1000; i++)
          FileEntryView(
            name: "$i.txt",
            kind: FileKind.file,
            size: 10,
            hidden: false,
            kept: false,
          ),
      ];
      t.apply(HomesUpdate(homes: [_withFiles(homes.first, entries: entries)]));
      await show(tester, t.store);
      expect(find.text("1.txt"), findsOneWidget);
      expect(find.text("1000.txt"), findsNothing);
      expect(tester.widgetList(find.byType(ListTile)).length, lessThan(50));
    });

    testWidgets("a home that needs an update lists, but changes nothing", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      t.apply(HomesUpdate(homes: [_withFiles(homes.first, changes: false)]));
      await show(tester, t.store);
      expect(find.text("data.csv"), findsOneWidget);
      expect(
        find.text(
          "This computer needs an update before files can be changed there.",
        ),
        findsOneWidget,
      );
      expect(find.byTooltip("Upload"), findsNothing);
      expect(find.byTooltip("New folder"), findsNothing);
      expect(find.byTooltip("More for data.csv"), findsNothing);

      // A file a message carries whole opens, and downloads, from it.
      await tester.tap(find.text("data.csv"));
      await tester.pump();
      expect(t.dispatched.last, isA<ReadFileIntent>());
      const csv = "country,contractors\nGermany,42\n";
      final read = TextFileState(size: csv.length, text: csv);
      t.apply(
        HomesUpdate(
          homes: [_withFiles(homes.first, changes: false, file: read)],
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining("Germany,42"), findsOneWidget);
      expect(find.text("Download"), findsOneWidget);

      // A larger one, which this home can't read by ranges, can't.
      const large = TooLargeFileState(size: 3000000, limit: 2097152);
      t.apply(
        HomesUpdate(
          homes: [_withFiles(homes.first, changes: false, file: large)],
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.text(
          "This file is 3.0 MB, too large to show or download here. Ask "
          "lexe.bot about it in a chat.",
        ),
        findsOneWidget,
      );
      expect(find.text("Download"), findsNothing);
    });

    testWidgets("a home that's gone, with the way to another", (tester) async {
      final t = TestStore()..signIn();
      final shown = [_withFiles(homes.first), _withFiles(homes.last)];
      t.apply(HomesUpdate(homes: shown));
      await show(tester, t.store);
      await pickHome(tester, "Work laptop");
      await tester.pumpAndSettle();

      t.apply(HomesUpdate(homes: [shown.first]));
      await tester.pumpAndSettle();
      expect(find.text("There's no such home."), findsOneWidget);
      await tester.tap(find.text("See Cloud's files"));
      await tester.pumpAndSettle();
      expect(find.text("data.csv"), findsOneWidget);
    });
  });

  group("changes", () {
    testWidgets("uploads the files picked, asking before a replace", (
      tester,
    ) async {
      final picked = [
        XFile.fromData(Uint8List(10), path: "data.csv"),
        XFile.fromData(Uint8List(20), path: "plan.txt"),
      ];
      final store = await listed(tester, pickFiles: () async => picked);
      await tester.tap(find.byTooltip("Upload"));
      await tester.pump();
      await untilShown(tester, find.text("Replace data.csv?"));
      await untilListed(tester, store, (names) => names.contains("plan.txt"));
      expect(entries(tester), contains("plan.txt"));

      await tester.tap(find.text("Skip"));
      await tester.pumpAndSettle();
      expect(find.text("Replace data.csv?"), findsNothing);
      expect(store.transfers.all, isEmpty);
    });

    testWidgets(
      "on a desktop, uploads the files dropped, asking as picked",
      (tester) async {
        final dir = await dropFolder(
          tester,
          files: ["data.csv", "plan.txt"],
          folders: ["photos"],
        );
        final store = await listed(tester);
        final outline = find.byWidgetPredicate(
          (widget) =>
              widget is CustomPaint &&
              widget.foregroundPainter is DashedOutline,
        );
        await dragFiles(tester, find.byType(FileDrop));
        expect(outline, findsOne);

        await dropFiles(tester, [
          for (final name in ["data.csv", "plan.txt", "photos"])
            "${dir.path}/$name",
        ]);
        await untilShown(tester, find.text("Replace data.csv?"));
        await untilListed(tester, store, (names) => names.contains("plan.txt"));
        expect(outline, findsNothing);
        await tester.tap(find.text("Skip"));
        await tester.pumpAndSettle();
        expect(find.text("Only files upload here, not folders."), findsOne);
        expect(entries(tester), isNot(contains("photos")));
      },
      variant: desktop,
    );

    testWidgets(
      "on a desktop, uploads into the folder dropped on, though another opens",
      (tester) async {
        final dir = await dropFolder(tester, files: ["plan.txt"]);
        final store = await listed(tester);
        final into = <String>[];
        final uploads = store.transfers.uploaded.listen(
          (uploaded) => into.add(uploaded.folder),
        );
        addTearDown(uploads.cancel);

        await dragFiles(tester, find.byType(FileDrop));
        await dropFiles(tester, ["${dir.path}/plan.txt"]);
        // "notes" opens, and lists outside the fake clock, so a drop that
        // waited on anything would land there.
        await tester.tap(find.text("notes"));
        await tester.runAsync(
          () =>
              until(() => listedNames(store)?.contains("summary.md") ?? false),
        );
        await drawUntil(tester, () => into.isNotEmpty, what: "the upload");
        expect(into, [""]);
      },
      variant: desktop,
    );

    testWidgets("makes a folder, saying why a name can't be", (tester) async {
      await listed(tester);
      await tester.tap(find.byTooltip("New folder"));
      await tester.pumpAndSettle();
      await name(tester, "a/b", "Make");
      expect(find.text("A name can't hold a /."), findsOneWidget);

      await tester.tap(find.byTooltip("New folder"));
      await tester.pumpAndSettle();
      await name(tester, "..", "Make");
      expect(find.text("That name is taken by the system."), findsOneWidget);

      await tester.tap(find.byTooltip("New folder"));
      await tester.pumpAndSettle();
      await name(tester, "notes", "Make");
      await untilShown(tester, find.text("notes is already there."));

      await tester.tap(find.byTooltip("New folder"));
      await tester.pumpAndSettle();
      await name(tester, "ideas", "Make");
      await untilShown(tester, find.text("ideas"));
      expect(find.text("notes is already there."), findsNothing);
      expect(entries(tester).take(4), [
        "companies",
        "ideas",
        "notes",
        "private",
      ]);
    });

    testWidgets("hides what a person didn't put there, until asked", (
      tester,
    ) async {
      await listed(tester);
      expect(entries(tester), hasLength(9));
      expect(find.text("lost+found"), findsNothing);

      await tester.tap(find.byTooltip("Show hidden (3)"));
      await tester.pumpAndSettle();
      expect(entries(tester).take(3), [".cache", "companies", "lost+found"]);
      expect(find.byTooltip("Hide hidden"), findsOneWidget);

      await tester.tap(find.byTooltip("Hide hidden"));
      await tester.pumpAndSettle();
      expect(entries(tester), hasLength(9));
      expect(find.byTooltip("Show hidden (3)"), findsOneWidget);
    });

    testWidgets("renames, but never over another", (tester) async {
      await listed(tester);
      await menu(tester, "data.csv", "Rename");
      expect(find.text("New name for data.csv"), findsOneWidget);
      final field = tester.widget<TextField>(find.byType(TextField));
      expect(field.controller!.selection.textInside("data.csv"), "data");

      await name(tester, "logo.png", "Rename");
      await untilShown(tester, find.text("logo.png is already there."));

      await menu(tester, "data.csv", "Rename");
      await name(tester, "figures.csv", "Rename");
      await untilShown(tester, find.text("figures.csv"));
      expect(find.text("data.csv"), findsNothing);
    });

    testWidgets("deletes once confirmed, a folder with all it holds", (
      tester,
    ) async {
      final store = await listed(tester);
      await menu(tester, "data.csv", "Delete");
      expect(find.text("Delete data.csv?"), findsOneWidget);
      expect(find.text("It can't be brought back."), findsOneWidget);
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      expect(find.text("data.csv"), findsOneWidget);

      await menu(tester, "companies", "Delete");
      expect(
        find.text("Delete companies and everything in it?"),
        findsOneWidget,
      );
      await tester.tap(find.widgetWithText(FilledButton, "Delete"));
      await tester.pump();
      await untilListed(tester, store, (names) => !names.contains("companies"));
      expect(find.text("companies"), findsNothing);

      await menu(tester, "private", "Delete");
      await tester.tap(find.widgetWithText(FilledButton, "Delete"));
      await tester.pump();
      await untilShown(
        tester,
        find.text("The computer doesn't let lexe.bot change this folder."),
      );
      await tester.tap(find.text("Dismiss"));
      await tester.pumpAndSettle();
      expect(
        find.text("The computer doesn't let lexe.bot change this folder."),
        findsNothing,
      );
    });

    testWidgets("downloads a file, saved for Open", (tester) async {
      final saver = TestSaver();
      final store = await listed(tester, saver: saver);
      await menu(tester, "data.csv", "Download");
      await drawUntil(
        tester,
        () => store.transfers.all.firstOrNull?.state is SavedTransfer,
      );
      expect(find.text("Saved"), findsOneWidget);
      expect(find.text("Open"), findsOneWidget);
    });
  });

  group("a file open", () {
    /// Shows "Cloud"'s file at `file` on the Files page of `store`, as a
    /// link opens it, until `shown`.
    Future<void> showFile(
      WidgetTester tester,
      ClientStore store,
      String file,
      Finder shown,
    ) async {
      // A page shown before closes its file as it goes, as a page left
      // does, before this one reads.
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: FilesPage(store: store, home: cloud(store)!.id, file: file),
        ),
      );
      await untilShown(tester, shown);
    }

    /// Opens file `name` in the folder shown, once its home read it.
    Future<void> open(WidgetTester tester, String name, Finder then) async {
      await tester.tap(find.text(name));
      await tester.pump();
      await untilShown(tester, then);
    }

    /// Uploads `file` into "Cloud"'s top folder, and lists it.
    Future<void> uploaded(
      WidgetTester tester,
      ClientStore store,
      XFile file,
    ) async {
      await tester.runAsync(() async {
        final uploaded = store.transfers.uploaded.first;
        await store.transfers.upload(cloud(store)!.id, "", [file], const []);
        await uploaded;
      });
      await tester.tap(find.byTooltip("Refresh"));
      await tester.pump();
      await untilShown(tester, find.text(file.name));
    }

    testWidgets("markdown shows as a reply does", (tester) async {
      await listed(tester);
      await tapAndList(tester, "notes", "summary.md");
      await open(tester, "summary.md", find.text("Summary"));
      expect(find.text("To do: book flights"), findsOneWidget);
      expect(find.text("# Summary"), findsNothing);
      expect(find.text("Download"), findsOneWidget);
    });

    testWidgets("a paragraph wrapped in the file is one", (tester) async {
      final store = await listed(tester);
      const text = "Rain fell\nall day\nin town.";
      final file = XFile.fromData(utf8.encode(text), path: "wrapped.md");
      await uploaded(tester, store, file);
      final paragraph = find.text(
        "Rain fell all day in town.",
        findRichText: true,
      );
      await open(tester, "wrapped.md", paragraph);
      expect(paragraph, findsOneWidget);
    });

    testWidgets("a long file's footnote scrolls to its note", (tester) async {
      final store = await listed(tester);
      final text = [
        "Rain fell[^1].",
        for (var i = 0; i < 80; i++) "Paragraph $i.",
        "[^1]: Counted at the airport.",
      ].join("\n\n");
      final file = XFile.fromData(utf8.encode(text), path: "rain.md");
      await uploaded(tester, store, file);
      final citing = find.textContaining("Rain fell", findRichText: true);
      await open(tester, "rain.md", citing);
      final note = find.textContaining("Counted at", findRichText: true);
      expect(note.hitTestable(), findsNothing);

      await tester.tapOnText(
        find.textRange.ofSubstring("1", descendentOf: citing),
      );
      await tester.pump();
      expect(note.hitTestable(), findsOneWidget);
    });

    testWidgets("text shows as it is, and downloads as it was read", (
      tester,
    ) async {
      final saver = TestSaver();
      final store = await listed(tester, saver: saver);
      final csv = find.textContaining("Germany,42,EUR");
      await open(tester, "data.csv", csv);
      final shown = tester.widget<Text>(csv);
      expect(shown.data, startsWith("country,contractors,currency\n"));
      expect(shown.style?.fontFamily, Fonts.fontMono.fontFamily);
      // Selectable, as a reply is; a folder's listing isn't. The trail, the
      // file's head and the way back stand outside the selection.
      expect(find.byType(SelectionArea), findsOneWidget);
      final outside = find.byWidgetPredicate(
        (widget) => widget is SelectionContainer && widget.registrar == null,
      );
      for (final text in ["Back to Cloud", "data.csv"]) {
        expect(
          find.ancestor(of: find.text(text), matching: outside),
          findsWidgets,
          reason: "$text is selectable",
        );
      }

      await tester.tap(find.text("Download"));
      await drawUntil(
        tester,
        () => store.transfers.all.firstOrNull?.state is SavedTransfer,
      );
      final saved = File("${saver.folder.path}/data.csv").readAsStringSync();
      expect(saved, "${shown.data}\n");
    });

    testWidgets("a file that isn't text offers Download", (tester) async {
      await listed(tester);
      await open(
        tester,
        "archive.zip",
        find.text(
          "This file isn't text, so it can't be shown here. Download it to "
          "open it.",
        ),
      );
      expect(find.text("Download"), findsOneWidget);
    });

    testWidgets("a picture shows, as its home sent it whole", (tester) async {
      await listed(tester);
      await open(tester, "logo.png", picture("logo.png"));
      expect(find.text("Download"), findsOneWidget);

      await tester.tap(find.text("Back to Cloud"));
      await tester.pumpAndSettle();
      expect(find.text("archive.zip"), findsOneWidget);
    });

    testWidgets("a larger picture shows, read by ranges", (tester) async {
      final store = await listed(tester);
      final big = Uint8List(3 * 1024 * 1024);
      await uploaded(tester, store, XFile.fromData(big, path: "big.png"));
      await open(tester, "big.png", picture("big.png"));
    });

    testWidgets("an SVG shows, from its text", (tester) async {
      final store = await listed(tester);
      // Its script and the picture it names elsewhere are left out.
      const svg =
          '<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">'
          '<rect width="40" height="20" fill="#3a6"/>'
          '<script>fetch("https://example.com/")</script>'
          '<image href="https://example.com/a.png" width="40" height="20"/>'
          "</svg>";
      final file = XFile.fromData(utf8.encode(svg), path: "dot.svg");
      await uploaded(tester, store, file);

      await open(tester, "dot.svg", picture("dot.svg"));
      await drawUntil(
        tester,
        () => tester.getSize(picture("dot.svg")).width == 40,
        what: "the SVG drawn",
      );
      expect(find.textContaining("can't be shown here"), findsNothing);
    });

    testWidgets("a file larger than a message offers Download", (tester) async {
      await listed(tester);
      final note = find.text(
        "This file is 2.4 MB, too large to show here. Download it to open "
        "it.",
      );
      await open(tester, "server.log", note);
      expect(find.text("Download"), findsOneWidget);
      // A note about the file stands outside the file's selection.
      expect(
        find.ancestor(
          of: note,
          matching: find.byWidgetPredicate(
            (widget) =>
                widget is SelectionContainer && widget.registrar == null,
          ),
        ),
        findsOneWidget,
      );
    });

    testWidgets("a file a chat links to opens in its folder, as any other: "
        "a hidden one too, and a deleted one says why", (tester) async {
      final store = await start(tester, "connections_none");
      Future<void> linked(String file, Finder shown) =>
          showFile(tester, store, file, shown);

      await linked("~/notes/summary.md", find.text("To do: book flights"));
      expect(find.text("Back to notes"), findsOneWidget);
      await linked(".bash_history", find.textContaining("cat notes/summary"));
      await linked("~/notes/gone.md", find.text("No such file."));
      expect(find.text("Try again"), findsOneWidget);
    });

    const pdf = "companies/acme/proposal.pdf";

    testWidgets(
      "a PDF opens in the system's viewer, from a file of its own",
      (tester) async {
        final launcher = RecordingLauncher();
        final was = UrlLauncherPlatform.instance;
        UrlLauncherPlatform.instance = launcher;
        addTearDown(() => UrlLauncherPlatform.instance = was);
        final saver = TestSaver();
        final store = await start(tester, "connections_none", saver: saver);
        await showFile(tester, store, pdf, find.text("Open PDF"));
        expect(
          find.text("Open PDF shows it in your computer's own viewer."),
          findsOneWidget,
        );
        expect(find.text("Download"), findsOneWidget);

        await tester.tap(find.text("Open PDF"));
        await drawUntil(tester, () => launcher.opened.isNotEmpty);
        final opened = Uri.parse(launcher.opened.single).toFilePath();
        final place = saver.folder.uri.resolve("previews/proposal.pdf");
        expect(opened, File.fromUri(place).path);
        expect(File(opened).readAsBytesSync().take(5), utf8.encode("%PDF-"));
      },
      variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    );

    testWidgets("a phone's PDF has Download alone, which hands it on", (
      tester,
    ) async {
      final store = await start(tester, "connections_none");
      await showFile(tester, store, pdf, find.text("Download"));
      expect(find.text("Open PDF"), findsNothing);
      expect(find.textContaining("own viewer"), findsNothing);
    });
  });

  /// Opens the Files page over another, as a phone does, in folder "notes".
  Future<void> openNotes(WidgetTester tester) async {
    final store = await start(tester, "connections_none");
    tester.view.physicalSize = const Size(390, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => openFilesPage(context, store),
            child: const Text("Open Files"),
          ),
        ),
      ),
    );
    await tester.tap(find.text("Open Files"));
    // The page's way in, past its spinner, which never settles.
    await tester.pump(const Duration(seconds: 1));
    await untilShown(tester, find.text("archive.zip"));
    await tapAndList(tester, "notes", "summary.md");
  }

  group("copies", () {
    final asleepCopy = RegExp(
      r"^Cloud is asleep\. This is your copy from .+\.$",
    );
    final fromCopy = RegExp(r"^This is your copy from .+\.$");

    /// "Cloud"'s files, asleep, from this device's copies.
    Future<ClientStore> asleep(WidgetTester tester) async {
      final store = await start(tester, "files_asleep");
      await show(tester, store);
      await untilShown(tester, find.text("archive.zip"));
      return store;
    }

    testWidgets("a folder shows from its copy, the rest greyed out", (
      tester,
    ) async {
      await asleep(tester);
      expect(find.textContaining(asleepCopy), findsOneWidget);
      expect(find.text("Wake now"), findsOneWidget);
      ListTile tile(String name) =>
          tester.widget<ListTile>(find.byKey(ValueKey(name)));
      for (final name in ["companies", "notes", "heatmap.svg"]) {
        expect(tile(name).onTap, isNotNull, reason: name);
      }
      for (final name in [
        "private",
        "archive.zip",
        "data.csv",
        "logo.png",
        "recording.wav",
        "server.log",
      ]) {
        expect(tile(name).onTap, isNull, reason: name);
        expect(
          tester.widget<Text>(find.text(name)).semanticsLabel,
          "$name. Wake Cloud to open it.",
        );
      }
    });

    testWidgets("a file opens from its copy, then from its home once awake", (
      tester,
    ) async {
      await asleep(tester);
      await tapAndList(tester, "notes", "summary.md");
      await tapAndList(tester, "summary.md", "To do: book flights");
      expect(find.textContaining(asleepCopy), findsOneWidget);

      // While it wakes, the copy says only when it is from.
      await tester.tap(find.text("Wake now"));
      await tester.pump();
      await untilShown(tester, find.textContaining(fromCopy));
      expect(find.text("Wake now"), findsNothing);
      await drawUntil(
        tester,
        () => find.textContaining("This is your copy").evaluate().isEmpty,
        what: "the home's own",
      );
      expect(find.text("To do: book flights"), findsOneWidget);
    });

    testWidgets("a large picture shows from its copy", (tester) async {
      await asleep(tester);
      await tapAndList(tester, "heatmap.svg", "Download");
      await untilShown(tester, picture("heatmap.svg"));
    });

    testWidgets("a file it has no copy of waits for its home's wake", (
      tester,
    ) async {
      final store = await start(tester, "files_asleep");
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: FilesPage(store: store, file: "data.csv"),
        ),
      );
      await untilShown(
        tester,
        find.text("Cloud is asleep. Wake it to see its files."),
      );
    });

    testWidgets("a file that changed says so, and shows the new version "
        "once asked", (tester) async {
      final store = await start(tester, "files_change");
      await show(tester, store);
      await untilShown(tester, find.text("notes"));
      await tapAndList(tester, "notes", "summary.md");
      await tapAndList(tester, "summary.md", "To do: book flights");
      await untilShown(tester, find.text("This file has changed."));
      const added = "Added after you opened this file.";
      expect(find.text(added), findsNothing);

      await tester.tap(find.text("Show new version"));
      await tester.pump();
      await untilShown(tester, find.text(added));
      expect(find.text("This file has changed."), findsNothing);
    });

    testWidgets("a file that's gone says so, and stays on screen", (
      tester,
    ) async {
      final store = await start(tester, "files_change");
      await show(tester, store);
      final csv = find.textContaining("Germany,42,EUR");
      await untilShown(tester, find.text("data.csv"));
      await tester.tap(find.text("data.csv"));
      await tester.pump();
      await untilShown(tester, csv);
      await untilShown(tester, find.text("This file is no longer there."));
      expect(find.text("Show new version"), findsNothing);
      expect(csv, findsOneWidget);
    });

    test("a copy says when it's from, and why its home can't be asked", () {
      final store = (TestStore()..signIn()).store;
      final asleep = homes.first;
      // 3:12 PM, seen later that day and the next.
      final at = DateTime(2026, 12, 15, 15, 12).millisecondsSinceEpoch;
      final later = DateTime(2026, 12, 15, 18);
      final nextDay = DateTime(2026, 12, 16, 9);
      String says(HomeView home, {CreditsView? credits, DateTime? now}) =>
          copyNotice(home, credits, at, now: now ?? later).text;

      expect(
        says(asleep),
        matches(r"^Cloud is asleep\. This is your copy from 3:12\sPM\.$"),
      );
      expect(
        says(asleep, now: nextDay),
        matches(
          r"^Cloud is asleep\. This is your copy from Dec 15, 3:12\sPM\.$",
        ),
      );
      final waking = HomeView(
        id: asleep.id,
        kind: asleep.kind,
        name: asleep.name,
        selected: asleep.selected,
        connections: asleep.connections,
        connect: asleep.connect,
        memory: asleep.memory,
        secrets: asleep.secrets,
        state: const WakingHomeState(step: WakeStep.placing),
        files: asleep.files,
      );
      expect(says(waking), matches(r"^This is your copy from 3:12\sPM\.$"));
      expect(copyNotice(waking, null, at).action, isNull);

      // Out of credit, it says why first, and offers the credit's page.
      final read = store.readCredit!;
      final out = CreditsView(
        balanceMicro: 0,
        balance: "0 credits",
        spendable: "0 credits",
        outOfCredit: true,
        whyOut: WhyOut.usedUp,
        whyOutMessage: "The plan's credit is used up.",
        plan: read.plan,
        can: read.can,
        offer: read.offer,
        methods: read.methods,
      );
      expect(
        says(asleep, credits: out),
        matches(
          r"^Cloud is asleep\. The plan's credit is used up\. This is your "
          r"copy from 3:12\sPM\.$",
        ),
      );
    });
  });

  testWidgets("an X leaves the page from any folder", (tester) async {
    await openNotes(tester);
    expect(find.byIcon(LxIcons.back), findsNothing);

    await tester.tap(find.byIcon(LxIcons.close));
    await tester.pumpAndSettle();
    expect(find.byType(FilesPage), findsNothing);
    expect(find.text("Open Files"), findsOneWidget);
  });

  testWidgets("the system's back goes up, closes a file, then leaves", (
    tester,
  ) async {
    await openNotes(tester);
    await tester.tap(find.text("summary.md"));
    await tester.pump();
    await untilShown(tester, find.text("Summary"));
    expect(find.text("Back to notes"), findsOneWidget);

    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text("Back to notes"), findsNothing);
    expect(find.text("summary.md"), findsOneWidget);

    await tester.binding.handlePopRoute();
    await tester.pump();
    await untilShown(tester, find.text("archive.zip"));

    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.byType(FilesPage), findsNothing);
    expect(find.text("Open Files"), findsOneWidget);
  });

  test("an asleep home offers no wake until the credit is read", () {
    final asleep = filesNotice(homes.first, null)!;
    expect(asleep.text, "Cloud is asleep. Wake it to see its files.");
    expect(asleep.action, isNull);
  });

  test("a PDF's name, which its home gave, is made safe to write", () {
    final long = "a" * 300;
    for (final (name, safe) in [
      ("proposal.pdf", "proposal.pdf"),
      ("Q3 Report.PDF", "Q3 Report.pdf"),
      ("naïve résumé.pdf", "naïve résumé.pdf"),
      ("../../etc/passwd", "passwd.pdf"),
      ("a/b/..", "file.pdf"),
      (r"..\..\x:y*?.pdf", "xy.pdf"),
      ("  .hidden.pdf ", "hidden.pdf"),
      ("\u202Efdp.exe", "fdp.exe.pdf"),
      ("a\u0000b\nc.pdf", "abc.pdf"),
      ("$long.pdf", "${"a" * 196}.pdf"),
      ("${"é" * 150}.pdf", "${"é" * 98}.pdf"),
      ("${"あ" * 100}.pdf", "${"あ" * 65}.pdf"),
      ("${"😀a" * 60}.pdf", "${"a" * 60}.pdf"),
      ("${"𝐀" * 60}.pdf", "${"𝐀" * 49}.pdf"),
      ("", "file.pdf"),
      (".pdf", "file.pdf"),
      ("CON.pdf", "_CON.pdf"),
      ("con", "_con.pdf"),
      ("Nul .pdf", "_Nul.pdf"),
      ("COM1.pdf", "_COM1.pdf"),
      ("lpt9", "_lpt9.pdf"),
      ("LPT¹.pdf", "_LPT¹.pdf"),
      ("aux.tar.pdf", "_aux.tar.pdf"),
      ("console.pdf", "console.pdf"),
      ("COM10.pdf", "COM10.pdf"),
    ]) {
      expect(safePdfName(name), safe, reason: name);
      expect(utf8.encode(safe).length, lessThanOrEqualTo(200), reason: name);
    }
  });

  test("a download's name, which its home gave, is made safe to write", () {
    final long = "a" * 300;
    for (final (name, safe) in [
      ("data.csv", "data.csv"),
      ("notes/Q3 Report.docx", "Q3 Report.docx"),
      ("../../etc/passwd", "passwd"),
      (r"..\..\x:y*?.txt", "xy.txt"),
      ("  .bashrc ", "bashrc"),
      ("archive.tar.gz", "archive.tar.gz"),
      ("$long.csv", "${"a" * 196}.csv"),
      ("${"é" * 150}.md", "${"é" * 98}.md"),
      ("a.${"b" * 30}", "a.${"b" * 30}"),
      ("$long.${"b" * 30}", "a" * 200),
      ("", "file"),
      ("..", "file"),
      ("CON", "_CON"),
      ("prn.txt", "_prn.txt"),
      ("Com3.tar.gz", "_Com3.tar.gz"),
      ("contacts.txt", "contacts.txt"),
    ]) {
      expect(safeFileName(name), safe, reason: name);
      expect(utf8.encode(safe).length, lessThanOrEqualTo(200), reason: name);
    }
  });
}

/// `home`, online, with "Cloud"'s top folder listed, of `data.csv` or else
/// `entries`, and `data.csv` open as `file`, if given; changing files only if
/// `changes`.
HomeView _withFiles(
  HomeView home, {
  bool changes = true,
  FileState? file,
  List<FileEntryView> entries = const [
    FileEntryView(
      name: "data.csv",
      kind: FileKind.file,
      size: 1200,
      hidden: false,
      kept: false,
    ),
  ],
}) => HomeView(
  id: home.id,
  kind: home.kind,
  name: home.name,
  selected: home.selected,
  connections: home.connections,
  connect: home.connect,
  memory: home.memory,
  secrets: home.secrets,
  state: const OnlineHomeState(computer: ComputerView.ready),
  files: HomeFilesView(
    changesFiles: changes,
    hasTrash: false,
    folder: FolderView(
      path: "",
      state: ListedFolderState(entries: entries, more: false, readOnly: false),
      trashes: false,
    ),
    file: file == null
        ? null
        : FileView(path: "data.csv", name: "data.csv", state: file),
  ),
);

/// The picture shown of file `name`.
Finder picture(String name) => find.byWidgetPredicate(
  (widget) =>
      (widget is Image && widget.semanticLabel == name) ||
      (widget is SvgPicture && widget.semanticsLabel == name),
);
