// The Files page on the fake: each state of a home, "Cloud"'s folders and
// files, uploads, new folders, renames and deletions with their refusals,
// "Cloud"'s Trash, a file open as text, markdown or a picture, the copies
// this device keeps, and the system's back.

import 'dart:convert' show utf8;
import 'dart:io' show File;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart' show trashNote;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Align,
        AsleepHomeState,
        ComputerView,
        CreditsView,
        FailedTrashState,
        FileEntryView,
        FileKind,
        FileState,
        FileView,
        FolderView,
        HomeFilesView,
        HomeKind,
        HomeState,
        HomeView,
        HomesUpdate,
        Inline,
        ListFilesIntent,
        ListTrashIntent,
        ListedFolderState,
        ListedTrashState,
        LoadingTrashState,
        OnlineHomeState,
        ReadFileIntent,
        TableMdBlock,
        TextFileState,
        TextInline,
        TooLargeFileState,
        TrashEntryView,
        TrashState,
        WakeStep,
        WakingHomeState,
        WhyOut;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart' hide Align;
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_svg/flutter_svg.dart' show SvgPicture;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/files.dart'
    show
        copyNotice,
        filesNotice,
        pageCount,
        pageEntries,
        pagerNumbers,
        perPage,
        safeFileName,
        safePdfName;
import 'package:lexe_bot/route/files.dart' show FilesPage, openFilesPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxTheme, Space;
import 'package:lexe_bot/transfers.dart' show SavedTransfer;
import 'package:lexe_bot/widget/components.dart'
    show FadedEdgesState, SidewaysScroll;
import 'package:lexe_bot/widget/composer.dart' show PickFiles;
import 'package:lexe_bot/widget/drop.dart' show DashedOutline, FileDrop;
import 'package:lexe_bot/widget/markdown.dart' show Markdown;
import 'package:lexe_bot/widget/pager.dart' show Pager;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'credit_views.dart' show standingSummary;
import 'drops.dart';
import 'fake.dart';
import 'fixtures.dart';
import 'readable_text.dart' show expectReadableText;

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

  /// Shows the Files page of `store`, tall enough for "Cloud"'s files, as
  /// wide as a phone unless `width` says.
  Future<void> show(
    WidgetTester tester,
    ClientStore store, {
    PickFiles? pickFiles,
    double width = 390,
    ThemeData? theme,
  }) async {
    tester.view.physicalSize = Size(width, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: theme ?? LxTheme.light(),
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
    ThemeData? theme,
  }) async {
    final store = await start(tester, "connections_none", saver: saver);
    await show(tester, store, pickFiles: pickFiles, theme: theme);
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

  /// The labels of the folder's entries, in order.
  List<String> entries(WidgetTester tester) => [
    for (final tile in tester.widgetList<ListTile>(find.byType(ListTile)))
      ((tile.title! as Text).data!),
  ];

  /// Draws until the page's entries hold `done`. They stay while their folder
  /// or the Trash is listed again.
  Future<void> untilEntries(
    WidgetTester tester,
    bool Function(List<String> names) done,
  ) => drawUntil(tester, () => done(entries(tester)), what: "the entries");

  /// Picks home `name` in the app bar's picker.
  Future<void> pickHome(WidgetTester tester, String name) async {
    await tester.tap(find.byTooltip("Home"));
    // The menu's way in, past any spinner, which never settles: a frame to
    // start it, and one once it's done.
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text(name).last);
  }

  /// Picks `item` in the menu of a phone's header.
  Future<void> more(WidgetTester tester, String item) async {
    await tester.tap(find.byTooltip("More"));
    // The menu's way in and out, past any spinner, which never settles.
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text(item).last);
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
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
    for (final theme in [LxTheme.light(), LxTheme.dark()]) {
      testWidgets(
        "an awake home's folder: folders first, with sizes in ${theme.brightness.name}",
        (tester) async {
          await listed(tester, theme: theme);
          expect(entries(tester), [
            "archive",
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
          expectReadableText(tester);
        },
      );
    }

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
        "This computer doesn't give lexe.bot permission to open this folder.",
      );
      expect(find.text("Try again"), findsOneWidget);
      expect(find.byTooltip("Upload"), findsNothing);
    });

    testWidgets("an asleep home stays asleep until woken", (tester) async {
      final store = await start(tester, "signed_in");
      await show(tester, store);
      await tester.pump();
      expect(
        find.text("Cloud is asleep. Wake Cloud to see the files."),
        findsOneWidget,
      );
      // Nothing to refresh, nor any other of the header's.
      expect(find.byTooltip("Refresh"), findsNothing);
      expect(find.byTooltip("More"), findsNothing);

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
        find.text("Pair this device with Work laptop to see the files."),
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
          "Work laptop shares these folders with the agent. To share another "
          "folder, run this command on Work laptop: lexebot folders add "
          "<folder>";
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
        find.text("Cloud needs an update before its files can be changed."),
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
          "lexe.bot about the file in a chat.",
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

  group("pages", () {
    test("a page holds 100 entries, and one page holds none", () {
      expect(perPage, 100);
      expect(pageCount(0), 1);
      expect(pageCount(100), 1);
      expect(pageCount(101), 2);
      expect(pageCount(1000), 10);
      expect(pageCount(1001), 11);
    });

    test("finds the entries on a page", () {
      final entries = [for (var i = 1; i <= 250; i++) i];
      expect(pageEntries(entries, 1), entries.sublist(0, 100));
      expect(pageEntries(entries, 2).first, 101);
      expect(pageEntries(entries, 3), entries.sublist(200));
    });

    // A run of numbers left out.
    const int? out = null;

    test("a pager shows the first, the last, and the page with its "
        "neighbours", () {
      expect(pagerNumbers(1, 13), [1, 2, out, 13]);
      expect(pagerNumbers(2, 13), [1, 2, 3, out, 13]);
      expect(pagerNumbers(7, 13), [1, out, 6, 7, 8, out, 13]);
      expect(pagerNumbers(12, 13), [1, out, 11, 12, 13]);
      expect(pagerNumbers(13, 13), [1, out, 12, 13]);
    });

    test("a pager shows a number in place of a run of one left out", () {
      expect(pagerNumbers(3, 13), [1, 2, 3, 4, out, 13]);
      expect(pagerNumbers(4, 13), [1, 2, 3, 4, 5, out, 13]);
      expect(pagerNumbers(10, 13), [1, out, 9, 10, 11, 12, 13]);
    });

    test("a pager shows each of seven pages or fewer", () {
      expect(pagerNumbers(1, 1), [1]);
      expect(pagerNumbers(1, 2), [1, 2]);
      expect(pagerNumbers(2, 2), [1, 2]);
      expect(pagerNumbers(1, 7), [1, 2, 3, 4, 5, 6, 7]);
      expect(pagerNumbers(4, 7), [1, 2, 3, 4, 5, 6, 7]);
    });

    test("a pager leaves runs out of eight pages", () {
      expect(pagerNumbers(1, 8), [1, 2, out, 8]);
      expect(pagerNumbers(4, 8), [1, 2, 3, 4, 5, out, 8]);
      expect(pagerNumbers(5, 8), [1, out, 4, 5, 6, 7, 8]);
      expect(pagerNumbers(8, 8), [1, out, 7, 8]);
    });

    /// Files `1.txt` to `count.txt`, each name after `prefix`, but the
    /// `dir`th a folder, `inner`.
    List<FileEntryView> numbered(int count, {String prefix = "", int? dir}) => [
      for (var i = 1; i <= count; i++)
        FileEntryView(
          name: i == dir ? "inner" : "$prefix$i.txt",
          kind: i == dir ? FileKind.dir : FileKind.file,
          size: i == dir ? null : 10,
          hidden: false,
          kept: false,
        ),
    ];

    /// Shows "Cloud"'s folder of `entries`, holding more if `more`.
    Future<TestStore> folder(
      WidgetTester tester,
      List<FileEntryView> entries, {
      bool more = false,
    }) async {
      final t = TestStore()..signIn();
      final home = _withFiles(
        homes.first,
        hasTrash: true,
        entries: entries,
        more: more,
      );
      t.apply(HomesUpdate(homes: [home]));
      await show(tester, t.store);
      return t;
    }

    Finder scrollable() => find.byType(Scrollable).first;

    /// Scrolls the list down to its pager, and waits for the stretch of
    /// scrolling past its end to ease, else what's tapped next is drawn off
    /// its place.
    Future<void> toPager(WidgetTester tester) async {
      await tester.scrollUntilVisible(
        find.byType(Pager),
        1000,
        scrollable: scrollable(),
      );
      await tester.pumpAndSettle();
    }

    /// Presses `label` in the pager: a number, or a step by its tooltip.
    Future<void> press(WidgetTester tester, String label) async {
      await toPager(tester);
      final number = find.descendant(
        of: find.byType(Pager),
        matching: find.text(label),
      );
      await tester.tap(
        number.evaluate().isEmpty ? find.byTooltip(label) : number,
      );
      await tester.pump();
    }

    /// The list's scroll, from its top.
    double scrolled(WidgetTester tester) =>
        tester.state<ScrollableState>(scrollable()).position.pixels;

    testWidgets("a folder of more than 100 shows 100 and a pager, whose Next "
        "and numbers turn the page, to the list's top", (tester) async {
      final semantics = tester.ensureSemantics();
      await folder(tester, numbered(250));
      expect(find.text("1.txt"), findsOneWidget);
      expect(find.byType(Pager), findsNothing);
      await toPager(tester);
      expect(find.text("100.txt"), findsOneWidget);
      expect(find.text("101.txt"), findsNothing);

      // One labelled group, each number saying its page, the page shown
      // marked.
      expect(
        tester.getSemantics(find.bySemanticsLabel("Pages")),
        isSemantics(label: "Pages"),
      );
      expect(
        tester.getSemantics(find.bySemanticsLabel("Page 1")),
        isSemantics(isSelected: true, isButton: false),
      );
      expect(
        tester.getSemantics(find.bySemanticsLabel("Page 2")),
        isSemantics(isSelected: false, isButton: true, isEnabled: true),
      );
      expect(
        tester.getSemantics(find.bySemanticsLabel("Previous")),
        isSemantics(isButton: true, isEnabled: false),
      );
      semantics.dispose();

      await press(tester, "Next");
      expect(scrolled(tester), 0);
      expect(find.text("101.txt"), findsOneWidget);
      expect(find.text("1.txt"), findsNothing);

      await press(tester, "3");
      expect(scrolled(tester), 0);
      expect(find.text("201.txt"), findsOneWidget);
      expect(find.text("101.txt"), findsNothing);
      await toPager(tester);
      expect(find.text("250.txt"), findsOneWidget);
      final next = find.descendant(
        of: find.byTooltip("Next"),
        matching: find.byType(TextButton),
      );
      expect(tester.widget<TextButton>(next).onPressed, isNull);
    });

    testWidgets("a file opened from page 3 closes back to page 3, and the "
        "Trash too", (tester) async {
      final t = await folder(tester, numbered(250));
      await press(tester, "3");
      await tester.tap(find.text("201.txt"));
      await tester.pump();
      expect(t.dispatched.last, isA<ReadFileIntent>());
      await tester.tap(find.text("Back to Cloud"));
      await tester.pump();
      expect(find.text("201.txt"), findsOneWidget);
      expect(find.text("1.txt"), findsNothing);

      await more(tester, "Trash");
      expect(find.text(trashNote()), findsOneWidget);
      await tester.binding.handlePopRoute();
      await tester.pump();
      expect(find.text("201.txt"), findsOneWidget);
      expect(find.text("1.txt"), findsNothing);
    });

    testWidgets("a folder opened from page 3 shows its page 1, and going up "
        "returns to page 3; a crumb goes to page 1", (tester) async {
      final top = numbered(250, dir: 205);
      final t = await folder(tester, top);
      void listed(String folder, List<FileEntryView> entries) => t.apply(
        HomesUpdate(
          homes: [
            _withFiles(
              homes.first,
              hasTrash: true,
              folder: folder,
              entries: entries,
            ),
          ],
        ),
      );
      Future<void> open() async {
        await tester.tap(find.text("inner"));
        await tester.pump();
        expect((t.dispatched.last as ListFilesIntent).path, "inner");
        listed("inner", numbered(250, prefix: "in-"));
        await tester.pump();
        expect(find.text("in-1.txt"), findsOneWidget);
      }

      await press(tester, "3");
      await open();
      await press(tester, "2");
      expect(find.text("in-101.txt"), findsOneWidget);

      // The system's back goes up, to the page the folder was left at.
      await tester.binding.handlePopRoute();
      await tester.pump();
      expect((t.dispatched.last as ListFilesIntent).path, "");
      listed("", top);
      await tester.pump();
      expect(find.text("201.txt"), findsOneWidget);
      expect(find.text("1.txt"), findsNothing);

      await open();
      await tester.tap(find.widgetWithText(TextButton, "Cloud"));
      await tester.pump();
      expect((t.dispatched.last as ListFilesIntent).path, "");
      listed("", top);
      await tester.pump();
      expect(find.text("1.txt"), findsOneWidget);
      expect(find.text("201.txt"), findsNothing);
    });

    testWidgets("a folder of 100 or fewer has no pager", (tester) async {
      await folder(tester, numbered(100));
      await tester.scrollUntilVisible(
        find.text("100.txt"),
        1000,
        scrollable: scrollable(),
      );
      await tester.pump();
      expect(find.byType(Pager), findsNothing);
    });

    testWidgets("a folder that holds more says so on its last page alone", (
      tester,
    ) async {
      const words = "This folder holds more files than shown here.";
      await folder(tester, numbered(250), more: true);
      await toPager(tester);
      expect(find.text(words), findsNothing);
      await press(tester, "Next");
      await toPager(tester);
      expect(find.text(words), findsNothing);
      await press(tester, "Next");
      await toPager(tester);
      expect(find.text(words), findsOneWidget);
    });

    testWidgets("hiding hidden entries on a page that then isn't there shows "
        "the last, and showing them again, the page left", (tester) async {
      await folder(tester, [
        ...numbered(199),
        for (var i = 1; i <= 9; i++)
          FileEntryView(
            name: ".hidden-$i",
            kind: FileKind.file,
            size: 10,
            hidden: true,
            kept: false,
          ),
      ]);
      await more(tester, "Show hidden (9)");
      await press(tester, "3");
      expect(find.text(".hidden-2"), findsOneWidget);

      await more(tester, "Hide hidden");
      expect(find.text("101.txt"), findsOneWidget);
      expect(find.text(".hidden-2"), findsNothing);
      await toPager(tester);
      expect(find.text("199.txt"), findsOneWidget);
      final three = find.descendant(
        of: find.byType(Pager),
        matching: find.text("3"),
      );
      expect(three, findsNothing);

      await more(tester, "Show hidden (9)");
      expect(find.text(".hidden-9"), findsOneWidget);
      expect(find.text("199.txt"), findsNothing);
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
      await untilEntries(tester, (names) => names.contains("plan.txt"));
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
        await listed(tester);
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
        await untilEntries(tester, (names) => names.contains("plan.txt"));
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
      expect(entries(tester).take(5), [
        "archive",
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
      expect(entries(tester), hasLength(10));
      expect(find.text("lost+found"), findsNothing);

      await more(tester, "Show hidden (3)");
      expect(entries(tester).take(4), [
        ".cache",
        "archive",
        "companies",
        "lost+found",
      ]);

      await more(tester, "Hide hidden");
      expect(entries(tester), hasLength(10));
      expect(find.text("lost+found"), findsNothing);
    });

    testWidgets("on a desktop, showing hidden entries moves nothing in the "
        "header", (tester) async {
      final store = await start(tester, "connections_none");
      await show(tester, store, width: 1000);
      await untilShown(tester, find.text("archive.zip"));

      // Where the header's buttons are, and the toggle's icon and label.
      List<Rect> places(String label, IconData icon) => [
        for (final button in [
          find.byTooltip("New folder"),
          find.byTooltip("Upload"),
          find.ancestor(
            of: find.text(label),
            matching: find.bySubtype<TextButton>(),
          ),
          find.ancestor(
            of: find.text("Trash"),
            matching: find.bySubtype<TextButton>(),
          ),
          find.byTooltip("Refresh"),
          find.byIcon(icon),
        ])
          tester.getRect(button),
      ];
      const shows = "Show hidden (3)";
      const hide = "Hide hidden";
      final before = places(shows, LxIcons.visibility);
      final labelAt = tester.getTopLeft(find.text(shows));
      expect(find.text(hide), findsNothing);

      await tester.tap(find.text(shows));
      await tester.pumpAndSettle();
      expect(find.text("lost+found"), findsOneWidget);
      expect(places(hide, LxIcons.visibilityOff), before);
      expect(tester.getTopLeft(find.text(hide)), labelAt);
      expect(find.text(shows), findsNothing);
      expect(find.byIcon(LxIcons.visibility), findsNothing);
    });

    testWidgets("a phone's header holds New folder, Upload, and a menu that "
        "refreshes, shows hidden entries and opens the Trash, after the "
        "home's name, cut to fit", (tester) async {
      final t = TestStore()..signIn();
      t.apply(
        HomesUpdate(
          homes: [
            _withFiles(
              homes.first,
              name: "Work laptop",
              hasTrash: true,
              entries: const [
                FileEntryView(
                  name: ".cache",
                  kind: FileKind.dir,
                  hidden: true,
                  kept: false,
                ),
                FileEntryView(
                  name: "data.csv",
                  kind: FileKind.file,
                  size: 1200,
                  hidden: false,
                  kept: false,
                ),
              ],
            ),
            homes[1],
          ],
        ),
      );
      await show(tester, t.store);
      final tips = tester.widgetList<Tooltip>(
        find.descendant(
          of: find.byType(AppBar),
          matching: find.byType(Tooltip),
        ),
      );
      expect(tips.map((tip) => tip.message).toList(), [
        "Close",
        "Home",
        "New folder",
        "Upload",
        "More",
      ]);
      final name = find.descendant(
        of: find.byTooltip("Home"),
        matching: find.text("Work laptop"),
      );
      expect(tester.getSize(name).width, greaterThanOrEqualTo(32));

      // Its menu, in order.
      await tester.tap(find.byTooltip("More"));
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      final tops = [
        for (final item in ["Refresh", "Show hidden (1)", "Trash"])
          tester.getTopLeft(find.text(item).last).dy,
      ];
      expect(tops, [...tops]..sort());
      expect(tops.toSet(), hasLength(3));

      // Each does its work.
      int lists() => t.dispatched.whereType<ListFilesIntent>().length;
      final listed = lists();
      await tester.tap(find.text("Refresh").last);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(lists(), listed + 1);

      await more(tester, "Show hidden (1)");
      expect(entries(tester), [".cache", "data.csv"]);

      await more(tester, "Trash");
      expect(t.dispatched.last, isA<ListTrashIntent>());
      expect(find.text(trashNote()), findsOneWidget);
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

    testWidgets("a problem's Dismiss goes under its words at large text", (
      tester,
    ) async {
      const problem =
          "This computer doesn't give lexe.bot permission to change this "
          "file or folder.";
      await listed(tester);
      await menu(tester, "private", "Delete");
      await untilShown(tester, find.text(problem));
      final words = find.text(problem);
      final dismiss = find.widgetWithText(TextButton, "Dismiss");
      tester.view.physicalSize =
          const Size(600, 844) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(dismiss).dx,
        greaterThanOrEqualTo(tester.getTopRight(words).dx),
      );

      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(dismiss).dy,
        greaterThanOrEqualTo(tester.getBottomLeft(words).dy),
      );
      expect(tester.takeException(), isNull);
    });

    testWidgets("a delete in a folder that trashes moves the entry to the "
        "Trash unasked, and Undo puts it back", (tester) async {
      await listed(tester);
      await menu(tester, "data.csv", "Delete");
      expect(find.byType(AlertDialog), findsNothing);
      await untilEntries(tester, (names) => !names.contains("data.csv"));
      expect(find.text("data.csv"), findsNothing);
      expect(find.text("Moved data.csv to the Trash"), findsOneWidget);

      // Only what went to the Trash comes back from it.
      await tester.pumpAndSettle();
      await tester.tap(find.text("Undo"));
      await tester.pump();
      await untilEntries(tester, (names) => names.contains("data.csv"));
      expect(find.text("data.csv"), findsOneWidget);

      await menu(tester, "private", "Delete");
      expect(find.byType(AlertDialog), findsNothing);
      await untilShown(
        tester,
        find.text(
          "This computer doesn't give lexe.bot permission to change this "
          "file or folder.",
        ),
      );
      await tester.tap(find.text("Dismiss"));
      await tester.pumpAndSettle();
      expect(
        find.text(
          "This computer doesn't give lexe.bot permission to change this "
          "file or folder.",
        ),
        findsNothing,
      );
    });

    testWidgets("the notice of a delete keeps clear of a phone's home bar", (
      tester,
    ) async {
      tester.view.padding = const FakeViewPadding(bottom: 34);
      tester.view.viewPadding = const FakeViewPadding(bottom: 34);
      await listed(tester);
      tester.view.physicalSize = const Size(390, 844);
      await tester.pump();
      await menu(tester, "data.csv", "Delete");
      await untilEntries(tester, (names) => !names.contains("data.csv"));
      // Past its way in.
      await tester.pump(const Duration(seconds: 1));
      final notice = find.ancestor(
        of: find.text("Moved data.csv to the Trash"),
        matching: find.byType(Material),
      );
      expect(tester.getRect(notice.first).bottom, lessThanOrEqualTo(844 - 34));
    });

    testWidgets("a delete in a folder that doesn't trash asks first, and is "
        "for good, a folder with all it holds", (tester) async {
      final store = await start(tester, "sandbox_in_force");
      await show(tester, store);
      await pickHome(tester, "Work laptop");
      await tester.pump();
      await untilShown(tester, find.text("~/lexebot"));
      await tapAndList(tester, "~/lexebot", "todo.md");
      // A computer has no Trash, nor this folder hidden entries: Refresh is
      // alone, a button, with no menu.
      expect(find.byTooltip("New folder"), findsOneWidget);
      expect(find.byTooltip("More"), findsNothing);
      await tester.tap(find.byTooltip("Refresh"));
      await tester.pump();
      await untilShown(tester, find.text("todo.md"));

      await menu(tester, "todo.md", "Delete");
      expect(find.text("Delete todo.md?"), findsOneWidget);
      expect(find.text("Deleting can't be undone."), findsOneWidget);
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      expect(find.text("todo.md"), findsOneWidget);

      await menu(tester, "notes", "Delete");
      expect(find.text("Delete notes and everything in it?"), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, "Delete"));
      await tester.pump();
      await drawUntil(tester, () => find.text("notes").evaluate().isEmpty);
      expect(find.text("todo.md"), findsOneWidget);
      expect(find.text("Moved notes to the Trash"), findsNothing);
    });

    testWidgets("downloads a file, saved for Open", (tester) async {
      await listed(tester);
      await menu(tester, "data.csv", "Download");
      await untilShown(tester, find.text("Saved"));
      expect(find.text("Open"), findsOneWidget);
    });
  });

  group("the Trash", () {
    /// Opens "Cloud"'s Trash, once it lists what the fake starts it with.
    Future<void> openTrash(WidgetTester tester) async {
      await more(tester, "Trash");
      await untilShown(tester, find.text("drafts-2025"));
    }

    /// Draws until "Cloud"'s Trash is `T`.
    Future<void> untilTrash<T extends TrashState>(
      WidgetTester tester,
      ClientStore store,
    ) => drawUntil(tester, () => cloud(store)?.files.trash is T, what: "$T");

    testWidgets("offered by a home with one, while it can be asked", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      void cloudWith({
        bool hasTrash = true,
        bool changes = true,
        HomeState? state,
      }) => t.apply(
        HomesUpdate(
          homes: [
            _withFiles(
              homes.first,
              hasTrash: hasTrash,
              changes: changes,
              state: state,
            ),
          ],
        ),
      );
      // Wide, its header has room for it, by its name, and for Refresh.
      final trash = find.descendant(
        of: find.byType(AppBar),
        matching: find.text("Trash"),
      );
      cloudWith(hasTrash: false);
      await show(tester, t.store, width: 1000);
      expect(find.byTooltip("Upload"), findsOneWidget);
      expect(find.byTooltip("Refresh"), findsOneWidget);
      expect(trash, findsNothing);

      cloudWith();
      await tester.pump();
      expect(trash, findsOneWidget);
      expect(find.byTooltip("Refresh"), findsOneWidget);

      cloudWith(state: const AsleepHomeState());
      await tester.pump();
      expect(trash, findsNothing);

      cloudWith(changes: false);
      await tester.pump();
      expect(trash, findsNothing);
    });

    testWidgets("lists each entry's name, where it was and when, in the "
        "home's order, and opens none", (tester) async {
      final t = TestStore()..signIn();
      int on(int month, int day) =>
          DateTime(2025, month, day, 9, 14).millisecondsSinceEpoch;
      const far = "archive/a folder with a name far too long for a row's line";
      final trash = ListedTrashState(
        entries: [
          TrashEntryView(
            id: "plan.md",
            name: "plan.md",
            from: "notes/daily",
            deletedAt: on(12, 1),
            folder: false,
          ),
          TrashEntryView(
            id: "drafts",
            name: "drafts",
            from: "",
            deletedAt: on(11, 30),
            folder: true,
          ),
          TrashEntryView(
            id: "old.md",
            name: "old.md",
            from: far,
            deletedAt: on(11, 2),
            folder: false,
          ),
        ],
      );
      t.apply(
        HomesUpdate(
          homes: [_withFiles(homes.first, hasTrash: true, trash: trash)],
        ),
      );
      await show(tester, t.store, width: 1000);
      await tester.tap(find.text("Trash"));
      await tester.pump();
      expect(t.dispatched.last, isA<ListTrashIntent>());

      expect(find.text("Trash"), findsOneWidget);
      expect(find.text(trashNote()), findsOneWidget);
      expect(find.text("Back to Cloud"), findsOneWidget);
      expect(entries(tester), ["plan.md", "drafts", "old.md"]);
      Finder within(String id, Finder finder) =>
          find.descendant(of: find.byKey(ValueKey(id)), matching: finder);
      final from = within("plan.md", find.text("From Cloud › notes › daily"));
      final when = within("plan.md", find.text("Deleted on Dec 1, 2025"));
      expect(from, findsOne);
      expect(when, findsOne);
      // On one line while they fit.
      expect(tester.getTopLeft(when).dy, tester.getTopLeft(from).dy);
      expect(within("plan.md", find.byIcon(LxIcons.file)), findsOne);
      // The home folder itself, by the home's name.
      expect(within("drafts", find.text("From Cloud")), findsOne);
      expect(within("drafts", find.text("Deleted on Nov 30, 2025")), findsOne);
      expect(within("drafts", find.byIcon(LxIcons.folder)), findsOne);
      // Else each on a line of its own, cut to it.
      final farFrom = within(
        "old.md",
        find.text("From Cloud › archive › ${far.split("/").last}"),
      );
      final farWhen = within("old.md", find.text("Deleted on Nov 2, 2025"));
      expect(
        tester.getTopLeft(farWhen).dy,
        greaterThan(tester.getTopLeft(farFrom).dy),
      );
      expect(tester.getSize(farFrom).height, tester.getSize(farWhen).height);
      expect(
        tester.renderObject<RenderParagraph>(farFrom).didExceedMaxLines,
        isTrue,
      );
      // The same room above and below each row's text, however many its
      // lines: a row of two is about as high as a list tile of two, and one
      // of three grows by its third.
      Rect row(String id) => tester.getRect(find.byKey(ValueKey(id)));
      double above(String id) =>
          tester.getTopLeft(within(id, find.text(id))).dy - row(id).top;
      final room = above("plan.md");
      expect(row("plan.md").bottom - tester.getBottomLeft(when).dy, room);
      expect(above("old.md"), room);
      expect(row("old.md").bottom - tester.getBottomLeft(farWhen).dy, room);
      expect(row("plan.md").height, closeTo(72, 1));
      expect(
        row("old.md").height,
        row("plan.md").height + tester.getSize(farWhen).height,
      );

      final drafts = tester.widget<ListTile>(
        find.byKey(const ValueKey("drafts")),
      );
      expect(drafts.onTap, isNull);
      // The folder's own changes aren't offered there, nor itself.
      expect(find.byTooltip("New folder"), findsNothing);
      expect(find.byTooltip("Upload"), findsNothing);
      expect(
        find.descendant(of: find.byType(AppBar), matching: find.text("Trash")),
        findsNothing,
      );
      expect(find.byTooltip("Refresh"), findsOneWidget);
    });

    testWidgets("on a phone, refreshes by a button of its own, its header's "
        "one control", (tester) async {
      final t = TestStore()..signIn();
      t.apply(HomesUpdate(homes: [_withFiles(homes.first, hasTrash: true)]));
      await show(tester, t.store);
      // In the folder, Refresh shares a menu with the Trash.
      expect(find.byTooltip("Refresh"), findsNothing);
      await more(tester, "Trash");
      expect(find.text(trashNote()), findsOneWidget);

      expect(find.byTooltip("More"), findsNothing);
      final lists = t.dispatched.whereType<ListTrashIntent>().length;
      await tester.tap(find.byTooltip("Refresh"));
      await tester.pump();
      expect(t.dispatched.whereType<ListTrashIntent>(), hasLength(lists + 1));
    });

    testWidgets("loads at first, keeps its rows while listed again, and says "
        "why a listing failed", (tester) async {
      final t = TestStore()..signIn();
      void trash(TrashState? state) => t.apply(
        HomesUpdate(
          homes: [_withFiles(homes.first, hasTrash: true, trash: state)],
        ),
      );
      final listed = ListedTrashState(
        entries: [
          TrashEntryView(
            id: "plan.md",
            name: "plan.md",
            from: "",
            deletedAt: DateTime.now().millisecondsSinceEpoch,
            folder: false,
          ),
        ],
      );
      trash(null);
      await show(tester, t.store);
      await more(tester, "Trash");
      expect(find.text("Loading"), findsOneWidget);
      trash(const LoadingTrashState());
      await tester.pump();
      expect(find.text("Loading"), findsOneWidget);
      trash(listed);
      await tester.pump();
      expect(find.text("plan.md"), findsOneWidget);

      await tester.tap(find.byTooltip("Refresh"));
      trash(const LoadingTrashState());
      await tester.pump();
      expect(find.text("plan.md"), findsOneWidget);
      expect(find.text("Loading"), findsNothing);

      trash(const FailedTrashState(why: "The home didn't answer."));
      await tester.pump();
      expect(find.text("The home didn't answer."), findsOneWidget);
      expect(find.text("plan.md"), findsNothing);
      await tester.tap(find.text("Try again"));
      expect(t.dispatched.whereType<ListTrashIntent>(), hasLength(3));
    });

    testWidgets("Put back returns each entry where it was, renamed if its "
        "name is taken there, and says where", (tester) async {
      await listed(tester);
      // A folder in "notes" takes the name of the file trashed from there.
      await tapAndList(tester, "notes", "summary.md");
      await tester.tap(find.byTooltip("New folder"));
      await tester.pumpAndSettle();
      await name(tester, "ideas.md", "Make");
      await untilShown(tester, find.text("ideas.md"));
      await openTrash(tester);
      expect(entries(tester), ["ideas.md", "drafts-2025"]);

      await menu(tester, "drafts-2025", "Put back");
      await untilEntries(tester, (names) {
        // The rows stay while the Trash lists again.
        expect(find.text("Loading"), findsNothing);
        return !names.contains("drafts-2025");
      });
      expect(entries(tester), ["ideas.md"]);
      expect(find.text("Put back as Cloud › drafts-2025"), findsOneWidget);

      await menu(tester, "ideas.md", "Put back");
      await untilShown(tester, find.text("The Trash is empty."));
      // The last notice leaves before the next shows.
      await tester.pumpAndSettle();
      expect(
        find.text("Put back as Cloud › notes › ideas 2.md"),
        findsOneWidget,
      );
      expect(find.text("Empty Trash"), findsNothing);

      await tester.tap(find.text("Back to notes"));
      await tester.pump();
      await untilShown(tester, find.text("ideas 2.md"));
    });

    testWidgets("Delete for good and Empty Trash ask first, and do nothing "
        "when refused", (tester) async {
      final store = await listed(tester);
      await openTrash(tester);
      await menu(tester, "ideas.md", "Delete for good");
      expect(find.text("Delete ideas.md for good?"), findsOneWidget);
      expect(find.text("Deleting can't be undone."), findsOneWidget);
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();

      await menu(tester, "drafts-2025", "Delete for good");
      await tester.tap(find.widgetWithText(FilledButton, "Delete"));
      await tester.pump();
      await untilEntries(tester, (names) => !names.contains("drafts-2025"));
      expect(entries(tester), ["ideas.md"]);

      final empty = find.widgetWithText(OutlinedButton, "Empty Trash");
      await tester.tap(empty);
      await tester.pumpAndSettle();
      expect(find.text("Empty the Trash?"), findsOneWidget);
      expect(
        find.text("Everything in the Trash is deleted for good."),
        findsOneWidget,
      );
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip("Refresh"));
      await tester.pump();
      await untilTrash<LoadingTrashState>(tester, store);
      await untilTrash<ListedTrashState>(tester, store);
      // The page looks as it did before, so draw what the store holds now.
      await tester.pump();
      expect(entries(tester), ["ideas.md"]);

      await tester.tap(empty);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, "Empty Trash"));
      await tester.pump();
      await untilShown(tester, find.text("The Trash is empty."));
      // Past the question's way out.
      await tester.pump(const Duration(seconds: 1));
      expect(find.text("Empty Trash"), findsNothing);

      // The system's back goes to the folder it showed in the place of.
      await tester.binding.handlePopRoute();
      await tester.pump();
      await untilShown(tester, find.text("archive.zip"));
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
      await more(tester, "Refresh");
      await untilShown(tester, find.text(file.name));
    }

    testWidgets("markdown shows as a reply does", (tester) async {
      await listed(tester);
      await tapAndList(tester, "notes", "summary.md");
      await open(tester, "summary.md", find.text("Summary"));
      expect(find.text("To do: book flights"), findsOneWidget);
      expect(find.text("# Summary"), findsNothing);
      expect(find.text("Download"), findsOneWidget);
      // Selectable, as a reply is; a folder's listing isn't. The trail, the
      // file's head and the way back stand outside the selection.
      expect(find.byType(SelectionArea), findsOneWidget);
      final outside = find.byWidgetPredicate(
        (widget) => widget is SelectionContainer && widget.registrar == null,
      );
      for (final text in ["Back to notes", "summary.md"]) {
        expect(
          find.ancestor(of: find.text(text), matching: outside),
          findsWidgets,
          reason: "$text is selectable",
        );
      }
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
      const text = "country,contractors\nGermany,42";
      final file = XFile.fromData(utf8.encode(text), path: "data.txt");
      await uploaded(tester, store, file);
      final lines = find.textContaining("Germany,42");
      await open(tester, "data.txt", lines);
      // In a field, whose text can be selected, but not changed.
      final shown = tester.widget<TextField>(find.byType(TextField));
      expect(shown.controller!.text, text);
      expect(shown.readOnly, isTrue);
      expect(shown.style?.fontFamily, Fonts.fontMono.fontFamily);
      expect(find.byType(SelectionArea), findsNothing);

      await tester.tap(find.text("Download"));
      await drawUntil(
        tester,
        () => store.transfers.all.firstOrNull?.state is SavedTransfer,
      );
      final saved = File("${saver.folder.path}/data.txt").readAsStringSync();
      expect(saved, text);
    });

    testWidgets("a CSV shows as a table", (tester) async {
      await listed(tester);
      await open(tester, "data.csv", find.text("Germany"));
      final table = tester.widget<Table>(find.byType(Table));
      expect(table.children, hasLength(5));
      for (final cell in ["country", "contractors", "currency", "42", "SEK"]) {
        expect(find.text(cell), findsOneWidget);
      }
      expect(find.textContaining("Germany,"), findsNothing);
    });

    /// A note longer than a table's cell is wide.
    final long = "Call back after the holidays. " * 8;

    /// The size of the table's cell around `text`.
    Size cellSize(WidgetTester tester, Finder text) => tester.getSize(
      find.ancestor(of: text, matching: find.byType(Padding)).first,
    );

    testWidgets("a CSV's column is as wide as its cells, up to a cap, "
        "where a reply's narrows to fit", (tester) async {
      final store = await listed(tester);
      final csv = "date,note,link\n2026-05-18,$long,${"x" * 80}";
      final file = XFile.fromData(utf8.encode(csv), path: "calls.csv");
      await uploaded(tester, store, file);
      await open(tester, "calls.csv", find.text("2026-05-18"));
      final note = find.textContaining("Call back");

      final date = tester.getSize(find.text("2026-05-18"));
      expect(date.height, tester.getSize(find.text("date")).height);
      // On a phone, what shows of the table between its edges' fades.
      final view = tester.getSize(find.byType(SidewaysScroll)).width;
      final clear = view - 2 * FadedEdgesState.fade;
      expect(clear, lessThan(320));
      expect(cellSize(tester, note).width, clear);
      // A word past the cap breaks, rather than widen its column.
      expect(cellSize(tester, find.textContaining("xx")).width, clear);
      expect(tester.getSize(find.byType(Table)).width, greaterThan(390));

      tester.view.physicalSize = const Size(1000, 1600);
      await tester.pump();
      expect(cellSize(tester, note).width, 320 + 2 * Space.s300);
      tester.view.physicalSize = const Size(390, 1600);

      List<Inline> text(String text) => [TextInline(text: text)];
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: Markdown(
              blocks: [
                TableMdBlock(
                  align: const [Align.none, Align.none],
                  head: [text("date"), text("note")],
                  rows: [
                    [text("2026-05-18"), text(long)],
                  ],
                ),
              ],
            ),
          ),
        ),
      );
      expect(tester.getSize(find.byType(Table)).width, lessThanOrEqualTo(390));
      expect(cellSize(tester, note).width, lessThan(320));
    });

    testWidgets("a markdown file's table narrows to fit, as a reply's does", (
      tester,
    ) async {
      final store = await listed(tester);
      final text = "| date | note |\n|---|---|\n| 2026-05-18 | $long |\n";
      final file = XFile.fromData(utf8.encode(text), path: "calls.md");
      await uploaded(tester, store, file);
      await open(tester, "calls.md", find.text("2026-05-18"));
      expect(tester.getSize(find.byType(Table)).width, lessThanOrEqualTo(390));
      final note = find.textContaining("Call back");
      expect(cellSize(tester, note).width, lessThan(320));
    });

    testWidgets("a file that isn't text offers Download", (tester) async {
      await listed(tester);
      await open(
        tester,
        "archive.zip",
        find.text(
          "This file isn't text, so it can't be shown here. Download the file, "
          "then open the downloaded copy.",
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
        "This file is 2.4 MB, too large to show here. Download the file, then "
        "open the downloaded copy.",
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
      await linked("~/notes/gone.md", find.text("This file doesn't exist."));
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
          find.text("Open PDF shows the file in your computer's own viewer."),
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
          "$name. Wake Cloud to open the file.",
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
        find.text("Cloud is asleep. Wake Cloud to see the files."),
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
      final csv = find.text("Germany");
      await untilShown(tester, find.text("data.csv"));
      await tester.tap(find.text("data.csv"));
      await tester.pump();
      await untilShown(tester, csv);
      await untilShown(tester, find.text("This file no longer exists."));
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
        connectors: asleep.connectors,
        connect: asleep.connect,
        newChat: asleep.newChat,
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
        worth: read.worth,
        summary: standingSummary(WhyOut.usedUp),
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
    expect(asleep.text, "Cloud is asleep. Wake Cloud to see the files.");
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

/// `home`, online, named `name` if given, with "Cloud"'s folder at `folder`
/// listed, of `data.csv` or else `entries`, holding `more` if so, and
/// `data.csv` open as `file`, if given; changing files only if `changes`; and
/// with a Trash if `hasTrash`, listed as `trash`; online unless in `state`.
HomeView _withFiles(
  HomeView home, {
  String? name,
  bool changes = true,
  FileState? file,
  bool hasTrash = false,
  TrashState? trash,
  HomeState? state,
  String folder = "",
  bool more = false,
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
  name: name ?? home.name,
  selected: home.selected,
  connections: home.connections,
  connectors: home.connectors,
  connect: home.connect,
  newChat: home.newChat,
  memory: home.memory,
  secrets: home.secrets,
  state: state ?? const OnlineHomeState(computer: ComputerView.ready),
  files: HomeFilesView(
    changesFiles: changes,
    hasTrash: hasTrash,
    trash: trash,
    folder: FolderView(
      path: folder,
      state: ListedFolderState(entries: entries, more: more, readOnly: false),
      trashes: hasTrash,
    ),
    file: file == null
        ? null
        : FileView(
            path: "data.csv",
            askedPath: "data.csv",
            name: "data.csv",
            state: file,
          ),
  ),
);

/// The picture shown of file `name`.
Finder picture(String name) => find.byWidgetPredicate(
  (widget) =>
      (widget is Image && widget.semanticLabel == name) ||
      (widget is SvgPicture && widget.semanticsLabel == name),
);
