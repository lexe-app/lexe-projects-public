import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/app_rs.dart' as app_rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        AsleepHomeState,
        AtScheduleView,
        ChatRoutineChatView,
        ChatSummary,
        ChatsUpdate,
        CheckingDepositView,
        ConnectingHomeState,
        CronScheduleView,
        DeleteIntent,
        DeleteRoutineIntent,
        ErrorKind,
        ErrorView,
        FailedHomeState,
        FreshRoutineChatView,
        HomeFilesView,
        HomeKind,
        HomeView,
        HomesUpdate,
        MissedView,
        NextComputer,
        NoComputerHomeState,
        OfflineHomeState,
        OwnRoutineChatView,
        RoutineChatView,
        RoutineView,
        RoutinesUpdate,
        RunRoutineIntent,
        RunView,
        SaveRoutineIntent,
        ScheduleView,
        SettingsUpdate,
        SettingsView,
        UnknownScheduleView,
        WaitingView,
        WakeStep,
        WakingHomeState,
        WontRunMissedView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart' show DateFormat;
import 'package:lexe_bot/about.dart' show zoneName;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/file_edit.dart' show editsOf;
import 'package:lexe_bot/route/files.dart' show FilesPage, openFilesPage;
import 'package:lexe_bot/route/routines.dart'
    show
        Repeat,
        RoutineState,
        RoutinesPage,
        ScheduleText,
        asksFirst,
        chatChoices,
        cronWords,
        describeSchedule,
        openRoutines,
        switchLabel;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show ApprovalAnswer;
import 'package:lexe_bot/widget/components.dart' show Spinner, WholeWords;
import 'package:lexe_bot/widget/file_edit.dart' show FileText;
import 'package:lexe_bot/widget/posting_to.dart' show PostingTo;

import 'fake.dart';
import 'fixtures.dart';
import 'phone_width_test.dart' show phone;
import 'rename_chat_test.dart' show buttonPadding;

/// The routine form's button that saves: "Add routine" or "Save".
final saveButton = find.descendant(
  of: find.byType(AlertDialog),
  matching: find.byType(FilledButton),
);

RoutineView routine({
  String? name,
  RoutineChatView posts = const FreshRoutineChatView(),
  bool chatDeleted = false,
  bool enabled = true,
  bool done = false,
  bool auto = false,
  bool pending = false,
  bool running = false,
  int? lastRun,
  WaitingView? waiting,
  MissedView? missed,
  bool waitsForDevice = false,
  ScheduleView schedule = const CronScheduleView(expr: "0 9 * * *", tz: "UTC"),
}) => RoutineView(
  id: "r",
  home: "cloud",
  schedule: schedule,
  prompt: "Water the plants",
  name: name,
  posts: posts,
  chatDeleted: chatDeleted,
  enabled: enabled,
  done: done,
  auto: auto,
  pending: pending,
  running: running,
  lastRun: lastRun,
  waiting: waiting,
  missed: missed,
  waitsForDevice: waitsForDevice,
);

SettingsView settings({ApprovalMode mode = ApprovalMode.ask}) => SettingsView(
  modelFixed: false,
  mode: mode,
  send: sendAsk,
  memory: true,
  about: aboutNothing,
  deposit: const CheckingDepositView(),
  earlierDeposits: const [],
  verification: unverified,
  version: "lexe.bot 0.1.2",
);

/// Cron expressions and their words in `en_GB`, or null for a custom one.
/// The web's schedule.test.ts has the same rows.
const cronWordsTable = [
  ("30 18 * * *", "Every day at 18:30"),
  ("5 9 * * *", "Every day at 09:05"),
  ("0 10 * * 0-6", "Every day at 10:00"),
  ("0 18 * * 1-5", "Weekdays at 18:00"),
  ("0 18 * * 1,2,3,4,5", "Weekdays at 18:00"),
  ("0 10 * * 1", "Every Monday at 10:00"),
  ("0 10 * * 7", "Every Sunday at 10:00"),
  ("0 10 * * 1,4", "Every Monday and Thursday at 10:00"),
  ("0 10 * * 0,3,5", "Every Wednesday, Friday and Sunday at 10:00"),
  ("0 10 * * 0,6", "Weekends at 10:00"),
  ("0 10 * * 6,0", "Weekends at 10:00"),
  ("0 10 * * 6-7", "Weekends at 10:00"),
  ("0 10 1 * *", "Monthly on the 1st at 10:00"),
  ("0 10 22 * *", "Monthly on the 22nd at 10:00"),
  ("0 10 13 * *", "Monthly on the 13th at 10:00"),
  ("0 * * * *", "Every hour"),
  ("15 * * * *", "Every hour at :15"),
  ("0 */2 * * *", "Every 2 hours"),
  ("30 */6 * * *", "Every 6 hours at :30"),
  ("*/15 * * * *", "Every 15 minutes"),
  ("0,20,40 * * * *", "Every 20 minutes"),
  ("*/7 * * * *", null),
  ("0 */5 * * *", null),
  ("* * * * *", null),
  ("0 10,18 * * *", null),
  ("0 10 1 * 1", null),
  ("0 10 * 1 *", null),
  ("0 10 1-2 * *", null),
  ("0 25 * * *", null),
  ("0 10 * * MON", null),
  ("0 10 * *", null),
];

/// Cron expressions, and the choice of the form that shows each, with its
/// time and days. The web's schedule.test.ts has the same rows.
const formChoicesTable = [
  ("30 18 * * *", "daily", "18:30", <int>[]),
  ("5 9 * * 0-6", "daily", "09:05", <int>[]),
  ("5 9 * * 0-7", "daily", "09:05", <int>[]),
  ("0 18 * * 1-5", "weekdays", "18:00", <int>[]),
  ("0 18 * * 5,4,3,2,1", "weekdays", "18:00", <int>[]),
  ("0 10 * * 1", "weekly", "10:00", [1]),
  ("0 10 * * 7", "weekly", "10:00", [0]),
  ("0 10 * * 4,1", "weekly", "10:00", [1, 4]),
  ("0 10 * * 6-7", "weekly", "10:00", [0, 6]),
  ("0 10 * * 1-3", "weekly", "10:00", [1, 2, 3]),
  ("0 10 * * */2", "weekly", "10:00", [0, 2, 4, 6]),
  ("0 10 1 * *", "cron", null, <int>[]),
  ("0 10 1 * 1", "cron", null, <int>[]),
  ("0 10 * 1 1", "cron", null, <int>[]),
  ("0 10,18 * * 1", "cron", null, <int>[]),
  ("15 * * * *", "cron", null, <int>[]),
  ("*/15 * * * *", "cron", null, <int>[]),
  ("0 10 * * MON", "cron", null, <int>[]),
];

void main() {
  setUpAll(date_format.initializeDateLocaleData);

  group("a routine's schedule", () {
    test("puts each cron in words, or none", () {
      for (final (expr, words) in cronWordsTable) {
        expect(cronWords(expr, locale: "en_GB"), words, reason: expr);
      }
    });

    test("writes the time as the device's locale does", () {
      String? words(String locale) => cronWords("5 9 * * 1,2", locale: locale);
      expect(words("en_GB"), "Every Monday and Tuesday at 09:05");
      expect(words("de_DE"), "Every Monday and Tuesday at 09:05");
      expect(words("en_US"), "Every Monday and Tuesday at 9:05\u202fAM");
    });

    test(
      "reads with its time, a zone not the device's, a custom one apart",
      () {
        ScheduleText read(String expr, String tz) => describeSchedule(
          CronScheduleView(expr: expr, tz: tz),
          localZone: "Europe/Lisbon",
        );
        expect(read("30 7 * * *", "Europe/Berlin"), (
          words: "Every day at 7:30\u202fAM",
          code: null,
          zone: " (Europe/Berlin)",
        ));
        expect(read("30 7 * * *", "Europe/Lisbon").zone, "");
        expect(read("*/7 * * * *", "UTC"), (
          words: "Custom schedule",
          code: "*/7 * * * *",
          zone: " (UTC)",
        ));
      },
    );

    test("reads a one-off with its day, even today", () {
      final today = DateTime.now().copyWith(hour: 13, minute: 32);
      final day = DateFormat.MMMd().format(today);
      expect(
        describeSchedule(AtScheduleView(at: today.millisecondsSinceEpoch)),
        (words: "Once, $day, 1:32\u202fPM", code: null, zone: ""),
      );
    });

    testWidgets("shows in a row titled by the prompt, a custom one as code", (
      tester,
    ) async {
      const custom = CronScheduleView(expr: "*/7 * * * *", tz: "Etc/GMT+12");
      final t = TestStore()..signIn();
      t.apply(RoutinesUpdate(routines: [routine(schedule: custom)]));
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: RoutinesPage(store: t.store, onChat: (_) {}),
        ),
      );
      final tile = tester.widget<ListTile>(find.byType(ListTile));
      expect((tile.title! as Text).data, "Water the plants");

      final line = tester.widget<Text>(
        find.textContaining("Custom schedule */7 * * * * (Etc/GMT+12) · on "),
      );
      expect(line.textSpan!.toPlainText(), isNot(matches("[`'\"“”]")));
      final spans = (line.textSpan! as TextSpan).children!.cast<TextSpan>();
      final code = spans.singleWhere((span) => span.text == custom.expr);
      expect(code.style?.fontFamily, Fonts.fontMono.fontFamily);
    });
  });

  group("a routine's row", () {
    Future<TestStore> show(WidgetTester tester, RoutineView routine) async {
      final t = TestStore()..signIn();
      t.apply(RoutinesUpdate(routines: [routine]));
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: RoutinesPage(store: t.store, onChat: (_) {}),
        ),
      );
      return t;
    }

    testWidgets("reads a chat not listed as loading, until it is listed", (
      tester,
    ) async {
      const posts = ChatRoutineChatView(id: "notes");
      final t = await show(tester, routine(posts: posts));
      expect(find.textContaining(", in a chat still loading"), findsOne);

      t.apply(ChatsUpdate(chats: [chatSummary("notes", "Notes")]));
      await tester.pump();
      expect(find.textContaining(", in Notes"), findsOne);
    });

    testWidgets("reads a schedule it can't show, and asks before a delete, "
        "as the web does", (tester) async {
      final unknown = routine(schedule: const UnknownScheduleView());
      final t = await show(tester, unknown);
      expect(
        find.textContaining("On a schedule this app can't show"),
        findsOneWidget,
      );
      await tester.tap(find.byTooltip("Delete"));
      await tester.pumpAndSettle();
      expect(find.text("Delete this routine?"), findsOneWidget);
      expect(
        find.text(
          "The routine stops running, but the chats it posted to stay.",
        ),
        findsOneWidget,
      );
      await tester.tap(find.widgetWithText(FilledButton, "Delete"));
      await tester.pumpAndSettle();
      expect(t.dispatched, [DeleteRoutineIntent(id: unknown.id)]);
    });

    testWidgets("runs it now, and can't again until its home runs it", (
      tester,
    ) async {
      final t = await show(tester, routine());
      IconButton run() => tester.widget<IconButton>(
        find.widgetWithIcon(IconButton, LxIcons.run),
      );
      expect(run().tooltip, "Run now");
      await tester.tap(find.byTooltip("Run now"));
      expect(t.dispatched, [const RunRoutineIntent(id: "r")]);

      t.apply(RoutinesUpdate(routines: [routine(running: true)]));
      await tester.pump();
      expect(run().onPressed, isNull);
      expect(find.text("Running…"), findsOneWidget);
      expect(find.byType(Spinner), findsOneWidget);

      t.apply(RoutinesUpdate(routines: [routine(lastRun: 1)]));
      await tester.pump();
      expect(run().onPressed, isNotNull);
      expect(find.text("Running…"), findsNothing);
    });

    testWidgets("runs one that is off too", (tester) async {
      final t = await show(tester, routine(enabled: false));
      final run = tester.widget<IconButton>(
        find.widgetWithIcon(IconButton, LxIcons.run),
      );
      expect(run.onPressed, isNotNull);
      expect(run.tooltip, "Run now");
      await tester.tap(find.byTooltip("Run now"));
      expect(t.dispatched, [const RunRoutineIntent(id: "r")]);
    });

    testWidgets("is titled by its name, with its prompt under it", (
      tester,
    ) async {
      await show(tester, routine(name: "Plants"));
      final tile = tester.widget<ListTile>(find.byType(ListTile));
      expect((tile.title! as Text).data, "Plants");
      expect(find.text("Water the plants"), findsOneWidget);
    });

    testWidgets("says when one that ran once ran, with no switch", (
      tester,
    ) async {
      final at = DateTime.now().copyWith(hour: 1, minute: 32);
      final ran = "${DateFormat.MMMd().format(at)}, 1:32\u202fAM";
      final ms = at.millisecondsSinceEpoch;
      final once = AtScheduleView(at: ms);
      await show(tester, routine(schedule: once, lastRun: ms, done: true));
      expect(find.textContaining("Once, $ran · on "), findsOneWidget);
      expect(find.text("Ran $ran"), findsOneWidget);
      expect(find.byType(Switch), findsNothing);
      expect(find.byTooltip("Delete"), findsOneWidget);
    });
  });

  group("a routine's link, over Files", () {
    final files = find.byType(FilesPage, skipOffstage: false);
    // The nearest: its row is one too.
    final link = find
        .ancestor(
          of: find.textContaining("Waiting for you since "),
          matching: find.byType(InkWell),
        )
        .first;

    /// Lets a page or a question come or go.
    Future<void> pass(WidgetTester tester) async {
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
    }

    /// The routines over Files, each opened as the app does in a window of
    /// `window`: Files on a file, edited to "two" if `edited`. With the chats
    /// that the routines opened.
    Future<(ClientStore, List<String>)> show(
      WidgetTester tester,
      Size window, {
      required bool edited,
    }) async {
      tester.view.physicalSize = window;
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final t = TestStore()..signIn();
      const waiting = WaitingView(chat: "run", since: 1795046400000);
      t.apply(RoutinesUpdate(routines: [routine(waiting: waiting)]));
      await tester.pumpWidget(
        MaterialApp(theme: LxTheme.light(), home: const Scaffold()),
      );
      final app = tester.element(find.byType(Scaffold));
      final file = textFile("one");
      unawaited(
        openFilesPage(app, t.store, home: "cloud", file: file.askedPath),
      );
      await pass(tester);
      final view = HomeFilesView(
        changesFiles: true,
        hasTrash: false,
        file: file,
      );
      t.apply(HomesUpdate(homes: [cloudWith(view)]));
      await pass(tester);
      if (edited) {
        await tester.tap(find.text("Edit"));
        await pass(tester);
        await tester.enterText(find.byType(FileText), "two");
        await pass(tester);
        expect(editsOf(t.store).atStake, isTrue);
      }

      final chats = <String>[];
      unawaited(openRoutines(app, t.store, onChat: chats.add));
      await pass(tester);
      return (t.store, chats);
    }

    for (final (where, window) in [
      ("on a phone", const Size(390, 800)),
      ("in a wide window", const Size(1280, 800)),
    ]) {
      testWidgets("asks about an edit's changes first, $where", (tester) async {
        final (store, chats) = await show(tester, window, edited: true);
        await tester.tap(link);
        await pass(tester);
        expect(find.text("Discard changes?"), findsOneWidget);
        await tester.tap(find.text("Keep editing"));
        await pass(tester);
        expect(find.byType(RoutinesPage), findsOneWidget);
        expect(files, findsOneWidget);
        expect(find.text("two", skipOffstage: false), findsOneWidget);
        expect(editsOf(store).atStake, isTrue);
        expect(chats, isEmpty);

        await tester.tap(link);
        await pass(tester);
        await tester.tap(find.text("Discard"));
        await pass(tester);
        expect(find.byType(RoutinesPage), findsNothing);
        expect(files, findsNothing);
        expect(chats, ["run"]);
      });

      testWidgets("goes at once with no edit, $where", (tester) async {
        final (_, chats) = await show(tester, window, edited: false);
        final navigator = tester.state<NavigatorState>(find.byType(Navigator));
        tester.widget<InkWell>(link).onTap!();
        // Before anything is waited for.
        expect(chats, ["run"]);
        expect(navigator.canPop(), isFalse);
        await pass(tester);
        expect(find.byType(RoutinesPage), findsNothing);
        expect(files, findsNothing);
      });
    }
  });

  group("a routine's form", () {
    Future<TestStore> open(
      WidgetTester tester,
      List<RoutineView> routines,
    ) async {
      final t = TestStore()..signIn();
      t.apply(RoutinesUpdate(routines: routines));
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: RoutinesPage(store: t.store, onChat: (_) {}),
        ),
      );
      return t;
    }

    final name = find.widgetWithText(TextField, "Name (optional)");
    final zone = find.widgetWithText(TextField, "Time zone");

    Future<void> save(WidgetTester tester) async {
      await tester.tap(saveButton);
      await tester.pumpAndSettle();
    }

    testWidgets("is titled, and saves, as the web's", (tester) async {
      final edited = routine();
      await open(tester, [edited]);
      await tester.tap(find.byTooltip("New routine"));
      await tester.pumpAndSettle();
      expect(find.text("New routine"), findsWidgets);
      expect(find.widgetWithText(FilledButton, "Add routine"), findsOneWidget);
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      await tester.tap(find.text(edited.prompt));
      await tester.pumpAndSettle();
      expect(find.text("Edit routine"), findsOneWidget);
      expect(find.widgetWithText(FilledButton, "Save"), findsOneWidget);
    });

    testWidgets(
      "Edit routine keeps Save's padding at the largest text",
      (tester) async {
        await phone(tester, size: const Size(390, 844));
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final edited = routine();
        await open(tester, [edited]);
        await tester.tap(find.text(edited.prompt));
        await tester.pumpAndSettle();
        final standard = buttonPadding(tester, saveButton, "Save");

        tester.platformDispatcher.textScaleFactorTestValue = 3.12;
        await tester.pumpAndSettle();
        expect(
          buttonPadding(tester, saveButton, "Save"),
          closeTo(standard, 0.1),
        );
        expect(saveButton.hitTestable(), findsOne);
      },
      variant: const TargetPlatformVariant({TargetPlatform.iOS}),
    );

    for (final scale in [1.0, 3.118]) {
      testWidgets(
        "the first field label is inside its scroll view at $scale×",
        (tester) async {
          await phone(tester, size: const Size(390, 844));
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          final edited = routine();
          await open(tester, [edited]);
          await tester.tap(find.text(edited.prompt));
          await tester.pumpAndSettle();
          final dialog = find.byType(AlertDialog);
          final scroll = find.descendant(
            of: dialog,
            matching: find.byType(SingleChildScrollView),
          );
          final label = find.text("Message to the agent");
          final viewport = tester.getRect(scroll);
          final fieldLabel = tester.getRect(label);
          expect(fieldLabel.top, greaterThanOrEqualTo(viewport.top));
          expect(fieldLabel.bottom, lessThanOrEqualTo(viewport.bottom));
          expect(fieldLabel.left, greaterThanOrEqualTo(viewport.left));
          expect(fieldLabel.right, lessThanOrEqualTo(viewport.right));
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }

    testWidgets("says what it lacks once a save finds it, until it is given", (
      tester,
    ) async {
      final t = await open(tester, []);
      await tester.tap(find.byTooltip("New routine"));
      await tester.pumpAndSettle();
      expect(find.text("Say what the agent should do."), findsNothing);
      await save(tester);
      expect(find.text("Say what the agent should do."), findsOneWidget);

      await tester.enterText(
        find.widgetWithText(TextField, "Message to the agent"),
        "Water the plants",
      );
      await tester.pump();
      expect(find.text("Say what the agent should do."), findsNothing);
      await tester.enterText(zone, "");
      await save(tester);
      expect(find.text("Say when."), findsOneWidget);
      expect(t.dispatched.whereType<SaveRoutineIntent>(), isEmpty);

      await tester.enterText(zone, "Europe/Lisbon");
      await tester.pump();
      expect(find.text("Say when."), findsNothing);
      await save(tester);
      expect(t.dispatched.whereType<SaveRoutineIntent>(), hasLength(1));
    });

    testWidgets("saves a new routine's name, if given", (tester) async {
      final t = await open(tester, []);
      for (final typed in ["  Plants ", ""]) {
        await tester.tap(find.byTooltip("New routine"));
        await tester.pumpAndSettle();
        await tester.enterText(
          find.widgetWithText(TextField, "Message to the agent"),
          "Water the plants",
        );
        await tester.enterText(name, typed);
        await save(tester);
      }
      final saved = t.dispatched.whereType<SaveRoutineIntent>();
      expect(saved.map((intent) => intent.name), ["Plants", null]);
    });

    testWidgets("loads an edited one's name, and saves it cleared as none", (
      tester,
    ) async {
      final named = routine(name: "Plants");
      final t = await open(tester, [named]);
      await tester.tap(find.text("Plants"));
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(name).controller!.text, "Plants");
      expect(tester.widget<TextField>(name).maxLength, 60);
      await tester.enterText(name, "");
      await save(tester);
      final saved = t.dispatched.single as SaveRoutineIntent;
      expect((saved.id, saved.name), (named.id, null));
    });

    testWidgets("offers weekly, which needs a day at least", (tester) async {
      final t = await open(tester, []);
      await tester.tap(find.byTooltip("New routine"));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.widgetWithText(TextField, "Message to the agent"),
        "Water the plants",
      );
      await tester.tap(find.byType(DropdownButton<Repeat>));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Weekly").last);
      await tester.pumpAndSettle();
      expect(find.byType(FilterChip), findsNWidgets(7));
      expect(find.text("Pick at least one day."), findsOneWidget);
      await save(tester);
      expect(t.dispatched.whereType<SaveRoutineIntent>(), isEmpty);

      for (final day in ["Fri", "Mon"]) {
        final chip = find.widgetWithText(FilterChip, day);
        await tester.ensureVisible(chip);
        await tester.tap(chip);
        await tester.pump();
      }
      expect(find.text("Pick at least one day."), findsNothing);
      await save(tester);
      final saved = t.dispatched.whereType<SaveRoutineIntent>().single;
      expect((saved.schedule as CronScheduleView).expr, "0 9 * * 1,5");
    });

    testWidgets("loads a weekly one's days and time, and saves them", (
      tester,
    ) async {
      const schedule = CronScheduleView(expr: "30 7 * * 4,1", tz: "UTC");
      final t = await open(tester, [routine(schedule: schedule)]);
      await tester.tap(find.text("Water the plants"));
      await tester.pumpAndSettle();
      final repeat = find.byType(DropdownButton<Repeat>);
      expect(
        tester.widget<DropdownButton<Repeat>>(repeat).value,
        Repeat.weekly,
      );
      expect(find.text("7:30 AM"), findsOneWidget);
      FilterChip chip(String day) =>
          tester.widget(find.widgetWithText(FilterChip, day));
      const week = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
      expect(week.where((day) => chip(day).selected), ["Mon", "Thu"]);

      await tester.tap(find.widgetWithText(FilterChip, "Thu"));
      await tester.tap(find.widgetWithText(FilterChip, "Sun"));
      await tester.pump();
      await save(tester);
      final saved = t.dispatched.whereType<SaveRoutineIntent>().single;
      expect((saved.schedule as CronScheduleView).expr, "30 7 * * 0,1");
    });

    testWidgets("opens afresh after a save", (tester) async {
      final t = await open(tester, []);
      final repeat = find.byType(DropdownButton<Repeat>);
      final prompt = find.widgetWithText(TextField, "Message to the agent");
      final cron = find.widgetWithText(TextField, "Cron expression");
      await tester.tap(find.byTooltip("New routine"));
      await tester.pumpAndSettle();
      await tester.enterText(prompt, "Water the plants");
      await tester.tap(repeat);
      await tester.pumpAndSettle();
      await tester.tap(find.text("Custom").last);
      await tester.pumpAndSettle();
      await tester.enterText(cron, "0 9 * * 1");
      await save(tester);
      expect(t.dispatched.whereType<SaveRoutineIntent>(), hasLength(1));

      await tester.tap(find.byTooltip("New routine"));
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(prompt).controller!.text, "");
      expect(tester.widget<DropdownButton<Repeat>>(repeat).value, Repeat.daily);
      expect(cron, findsNothing);
    });

    testWidgets("says which zone its times are in", (tester) async {
      await open(tester, []);
      await tester.tap(find.byTooltip("New routine"));
      await tester.pumpAndSettle();
      final typed = tester.widget<TextField>(zone).controller!.text;
      expect(find.text("Times are in ${zoneName(typed)}."), findsOneWidget);
      await tester.enterText(zone, "America/Los_Angeles");
      await tester.pump();
      expect(find.text("Times are in Pacific Time."), findsOneWidget);

      // The zone's field, typed in, scrolled the form past "Once".
      final once = find.text("Once");
      await tester.ensureVisible(once);
      await tester.tap(once);
      await tester.pumpAndSettle();
      final local = app_rs.localTimeZone() ?? "this device's time zone";
      expect(find.text("Times are in ${zoneName(local)}."), findsOneWidget);
    });

    /// Sets the form's time to `minute` past its hour, typed in the picker.
    Future<void> setMinute(WidgetTester tester, int minute) async {
      final time = find.textContaining(RegExp(r"^\d{1,2}:\d\d"));
      await tester.ensureVisible(time);
      await tester.tap(time);
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip("Switch to text input mode"));
      await tester.pumpAndSettle();
      final fields = find.descendant(
        of: find.byType(TimePickerDialog),
        matching: find.byType(TextField),
      );
      await tester.enterText(fields.last, "$minute");
      await tester.tap(find.text("OK"));
      await tester.pumpAndSettle();
    }

    // The shared rows whose cron the form would write another way, such as
    // `0 10 * * 4,1`, each with the one it writes for 45 past its hour; then
    // a one-off whose seconds the form's time doesn't show.
    final kept = <(String, ScheduleView, ScheduleView)>[
      for (final (expr, _, _, _) in formChoicesTable)
        if (Repeat.parse(expr) case (
          :final repeat,
          time: final time?,
          :final days,
        ) when repeat.cron(time, days.toSet(), "") != expr)
          (
            expr,
            CronScheduleView(expr: expr, tz: "UTC"),
            CronScheduleView(
              expr: repeat.cron(time.replacing(minute: 45), days.toSet(), ""),
              tz: "UTC",
            ),
          ),
      (
        "a one-off at 8:00:30.123",
        AtScheduleView(
          at: DateTime(2026, 11, 14, 8, 0, 30, 123).millisecondsSinceEpoch,
        ),
        AtScheduleView(
          at: DateTime(2026, 11, 14, 8, 45).millisecondsSinceEpoch,
        ),
      ),
    ];

    /// `schedule` as saved, to compare and show.
    String asText(ScheduleView schedule) => switch (schedule) {
      AtScheduleView(:final at) => "at $at",
      CronScheduleView(:final expr, :final tz) => "$expr in $tz",
      _ => "$schedule",
    };

    for (final (label, schedule, moved) in kept) {
      testWidgets("keeps $label as written, until its time changes", (
        tester,
      ) async {
        final t = await open(tester, [routine(schedule: schedule)]);
        final row = find.text("Water the plants");
        await tester.tap(row);
        await tester.pumpAndSettle();
        await tester.enterText(name, "Plants");
        await save(tester);

        await tester.tap(row);
        await tester.pumpAndSettle();
        await setMinute(tester, 45);
        await save(tester);
        final saved = t.dispatched.whereType<SaveRoutineIntent>();
        expect(saved.map((intent) => asText(intent.schedule)), [
          asText(schedule),
          asText(moved),
        ]);
      });
    }
  });

  test("turns a repeat into cron and back", () {
    const time = TimeOfDay(hour: 18, minute: 5);
    for (final (repeat, days, expr) in [
      (Repeat.daily, <int>{}, "5 18 * * *"),
      (Repeat.weekdays, <int>{}, "5 18 * * 1-5"),
      (Repeat.weekly, {4, 1}, "5 18 * * 1,4"),
      (Repeat.hourly, <int>{}, "0 * * * *"),
    ]) {
      expect(repeat.cron(time, days, ""), expr);
      final parsed = Repeat.parse(expr);
      expect(parsed.repeat, repeat);
      expect(parsed.days.toSet(), days);
    }
    expect(Repeat.weekly.cron(time, {}, ""), "");
  });

  test("picks the repeat that writes a cron, or else custom", () {
    const repeats = {
      "daily": Repeat.daily,
      "weekdays": Repeat.weekdays,
      "weekly": Repeat.weekly,
      "cron": Repeat.custom,
    };
    String pad(int n) => n.toString().padLeft(2, "0");
    for (final (expr, choice, time, days) in formChoicesTable) {
      final parsed = Repeat.parse(expr);
      final at = parsed.time;
      expect(parsed.repeat, repeats[choice], reason: expr);
      expect(at == null ? null : "${pad(at.hour)}:${pad(at.minute)}", time);
      expect(parsed.days, days, reason: expr);
    }
  });

  test("says who answered an approval, and when", () {
    final at = DateTime.now().copyWith(hour: 12, minute: 34);
    expect(
      ApprovalAnswer(
        allow: true,
        by: "MacBook",
        at: at.millisecondsSinceEpoch,
      ).describe(),
      "Allowed on MacBook at 12:34\u202fPM",
    );
    expect(const ApprovalAnswer(allow: false).describe(), "Denied");
  });

  test("switchLabel: whether it is on", () {
    expect(switchLabel(routine()), "On");
    expect(switchLabel(routine(enabled: false)), "Off");
  });

  group("RoutineState", () {
    test("waits for a device before a change waits for its home", () {
      final waits = routine(waitsForDevice: true, pending: true);
      expect(RoutineState.of(waits), RoutineState.waits);
    });

    test("says what a change waits for, by its home's state", () {
      final pending = routine(pending: true);
      const error = ErrorView(kind: ErrorKind.network, message: "Can't");
      final cases = [
        (homes[0], const AsleepHomeState(), RoutineState.untilWake),
        (homes[0], const FailedHomeState(error: error), RoutineState.untilWake),
        (homes[1], const OfflineHomeState(), RoutineState.untilOnline),
        (
          homes[1],
          const FailedHomeState(error: error),
          RoutineState.untilOnline,
        ),
        (
          homes[0],
          const NoComputerHomeState(
            deletedAt: 1_700_000_000,
            next: NextComputer.withPlan,
          ),
          RoutineState.untilWake,
        ),
        (
          homes[0],
          const WakingHomeState(step: WakeStep.starting),
          RoutineState.pending,
        ),
        (homes[1], const ConnectingHomeState(), RoutineState.pending),
      ];
      for (final (home, state, expected) in cases) {
        final view = HomeView(
          id: home.id,
          kind: home.kind,
          name: home.name,
          selected: home.selected,
          connections: home.connections,
          connectors: home.connectors,
          connect: home.connect,
          newChat: home.newChat,
          files: home.files,
          memory: home.memory,
          secrets: home.secrets,
          state: state,
        );
        expect(RoutineState.of(pending, home: view), expected);
      }
      expect(RoutineState.of(pending), RoutineState.pending);
    });

    test("says when it last ran, or that it hasn't", () {
      final ran = routine(lastRun: 1_700_000_000_000);
      expect(RoutineState.of(ran), RoutineState.ran);
      expect(RoutineState.of(routine()), RoutineState.never);
      final done = routine(lastRun: 1_700_000_000_000, done: true);
      expect(RoutineState.of(done), RoutineState.done);
    });

    test("puts pending, then waiting, then missed, then the last run", () {
      const waiting = WaitingView(chat: "c", since: 1_700_000_000_000);
      const missed = WontRunMissedView(at: 1_700_000_000_000);
      const of = RoutineState.of;
      expect(
        of(routine(pending: true, waiting: waiting, missed: missed)),
        RoutineState.pending,
      );
      expect(
        of(routine(waiting: waiting, missed: missed, lastRun: 1)),
        RoutineState.waiting,
      );
      expect(of(routine(missed: missed, lastRun: 1)), RoutineState.missed);
    });

    test("says each state in its line", () {
      final now = DateTime(2026, 11, 13, 18);
      final earlier = DateTime(2026, 11, 6, 9, 5).millisecondsSinceEpoch;
      String line(RoutineState state, [RoutineView? of]) =>
          state.line(of ?? routine(), "Cloud", now: now);
      expect(
        line(RoutineState.waits),
        "Cloud can't start on its own yet, so the routine waits for one of "
        "your devices.",
      );
      expect(line(RoutineState.pending), "Waiting for Cloud");
      expect(
        line(RoutineState.untilWake),
        "Saved. Cloud picks up the change when it next wakes.",
      );
      expect(
        RoutineState.untilOnline.line(routine(), "Work laptop"),
        "Saved. Work laptop picks up the change when it is next online.",
      );
      expect(
        line(RoutineState.ran, routine(lastRun: earlier)),
        "Last ran Nov 6, 9:05 AM",
      );
      expect(
        line(RoutineState.done, routine(lastRun: earlier, done: true)),
        "Ran Nov 6, 9:05\u202fAM",
      );
      expect(line(RoutineState.never), "Hasn't run yet");
      expect(
        line(
          RoutineState.waiting,
          routine(
            waiting: WaitingView(chat: "c", since: earlier),
          ),
        ),
        "Waiting for you since Nov 6, 9:05\u202fAM",
      );
      expect(
        line(
          RoutineState.missed,
          routine(missed: WontRunMissedView(at: earlier)),
        ),
        "Missed Nov 6, 9:05\u202fAM. The routine won't run.",
      );
    });
  });

  test("says that approvals stop a routine while they ask first", () {
    expect(asksFirst(settings(), [routine()]), isTrue);
    expect(asksFirst(settings(), []), isFalse);

    // Not for a routine that goes ahead without asking, or is disabled.
    final auto = routine(auto: true);
    expect(asksFirst(settings(), [auto]), isFalse);
    expect(asksFirst(settings(), [auto, routine(enabled: false)]), isFalse);

    final autoMode = settings(mode: ApprovalMode.auto);
    expect(asksFirst(autoMode, [routine()]), isFalse);
    expect(asksFirst(null, [routine()]), isFalse);
  });

  test("says nothing of a routine that ran once, unless one is to run", () {
    final done = routine(done: true, lastRun: 1);
    expect(asksFirst(settings(), [done]), isFalse);
    expect(asksFirst(settings(), [done, routine()]), isTrue);
  });

  group("going ahead without asking", () {
    /// The routines page, signed in, with `routines` and approvals asking.
    Future<TestStore> open(
      WidgetTester tester,
      List<RoutineView> routines,
    ) async {
      final t = TestStore()..signIn();
      t.apply(SettingsUpdate(settings: settings()));
      t.apply(RoutinesUpdate(routines: routines));
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: RoutinesPage(store: t.store, onChat: (_) {}),
        ),
      );
      return t;
    }

    const allowed = "Skip approvals for this routine";

    bool switchedOn(WidgetTester tester) =>
        tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value;

    Future<void> toggleAndSave(WidgetTester tester) async {
      await tester.ensureVisible(find.text(allowed));
      await tester.tap(find.text(allowed));
      await tester.pumpAndSettle();
      await tester.tap(saveButton);
      await tester.pumpAndSettle();
    }

    testWidgets("a new routine asks, unless switched to go ahead", (
      tester,
    ) async {
      final t = await open(tester, []);
      await tester.tap(find.byTooltip("New routine"));
      await tester.pumpAndSettle();
      expect(switchedOn(tester), isFalse);

      await tester.enterText(
        find.widgetWithText(TextField, "Message to the agent"),
        "Water the plants",
      );
      await toggleAndSave(tester);
      final saved = t.dispatched.single as SaveRoutineIntent;
      expect(saved.prompt, "Water the plants");
      expect(saved.auto, isTrue);
    });

    testWidgets("an edit shows it, and saves it switched off", (tester) async {
      final auto = routine(auto: true);
      final t = await open(tester, [auto]);
      await tester.tap(find.text(auto.prompt));
      await tester.pumpAndSettle();
      expect(switchedOn(tester), isTrue);

      await toggleAndSave(tester);
      expect(t.dispatched, [
        SaveRoutineIntent(
          id: auto.id,
          home: auto.home,
          schedule: auto.schedule,
          prompt: auto.prompt,
          enabled: true,
          auto: false,
        ),
      ]);
    });

    testWidgets("the page says which routines go ahead, and which ask", (
      tester,
    ) async {
      const label = "Goes ahead without asking";
      const warning =
          "Approvals are on \"Ask me first\", so a routine stops at its first "
          "action and waits for you, unless you let it go ahead without "
          "asking.";
      await open(tester, [routine()]);
      expect(find.text(label), findsNothing);
      expect(find.text(warning), findsOneWidget);

      await open(tester, [routine(auto: true)]);
      expect(find.text(label), findsOneWidget);
      expect(find.text(warning), findsNothing);
    });
  });

  group("where a routine posts", () {
    /// A chat on `home` titled `title`, last active at `at`.
    ChatSummary chat(
      String id,
      String title,
      DateTime at, {
      String? home,
      bool incognito = false,
    }) => ChatSummary(
      id: id,
      home: home ?? "cloud",
      title: title,
      updatedAt: at.millisecondsSinceEpoch,
      run: RunView.idle,
      pending: false,
      held: true,
      unread: false,
      incognito: incognito,
    );

    /// The routines page over `routines`, with `chats`.
    Future<TestStore> show(
      WidgetTester tester,
      List<RoutineView> routines,
      List<ChatSummary> chats,
    ) async {
      final t = TestStore()..signIn();
      t.apply(ChatsUpdate(chats: chats));
      t.apply(RoutinesUpdate(routines: routines));
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: RoutinesPage(store: t.store, onChat: (_) {}),
        ),
      );
      return t;
    }

    /// [show], with the form open on routine `edit`, or on a new routine
    /// whose prompt is typed.
    Future<TestStore> open(
      WidgetTester tester,
      List<RoutineView> routines,
      List<ChatSummary> chats, {
      RoutineView? edit,
    }) async {
      final t = await show(tester, routines, chats);
      final opens = edit == null
          ? find.byTooltip("New routine")
          : find.text(edit.prompt);
      await tester.tap(opens);
      await tester.pumpAndSettle();
      if (edit == null) {
        await tester.enterText(
          find.widgetWithText(TextField, "Message to the agent"),
          "Water the plants",
        );
      }
      return t;
    }

    final posting = find.byType(PostingTo);
    final chatMenu = find.byType(DropdownButton<ChatRoutineChatView>);
    final homeMenu = find.byType(DropdownButton<String>);
    final chatName = find.widgetWithText(TextField, "Chat name (optional)");
    RoutineChatView inChat(String id) => ChatRoutineChatView(id: id);
    const own = OwnRoutineChatView();
    const fresh = FreshRoutineChatView();
    const same = "The same chat each\u00a0time";
    const each = "A new chat each\u00a0time";
    const existing = "Use an existing chat";
    const create = "Create a new chat for this routine";

    /// What "Posting to" has chosen, and its field's chat or name as typed.
    List<String> chosen(WidgetTester tester) {
      T only<T extends Widget>(bool Function(Widget) test) => tester.widget<T>(
        find.descendant(of: posting, matching: find.byWidgetPredicate(test)),
      );
      if (only<SegmentedButton<bool>>(
        (w) => w is SegmentedButton<bool>,
      ).selected.single) {
        return [each];
      }
      String name() => tester.widget<TextField>(chatName).controller!.text;
      if (find.text(create).evaluate().isEmpty) return [same, name()];
      final group = only<RadioGroup>((w) => w is RadioGroup);
      if ((group.groupValue as Enum).name == "own") {
        return [same, create, name()];
      }
      final menu = tester.widget<DropdownButton<ChatRoutineChatView>>(chatMenu);
      final item = menu.items!.where((i) => i.value == menu.value).firstOrNull;
      return [
        same,
        existing,
        switch (item?.child ?? menu.hint) {
          Text(:final data?) => data,
          Padding(child: WholeWords(:final text)) => text,
          final shown => fail("the chat shows as $shown"),
        },
      ];
    }

    /// The labels of the chats "Posting to" offers.
    List<String> offered(WidgetTester tester) => [
      for (final item
          in tester
              .widget<DropdownButton<ChatRoutineChatView>>(chatMenu)
              .items!)
        (item.child as Text).data!,
    ];

    /// The name the chat gets if none is typed, as its field's hint says.
    String? hint(WidgetTester tester) =>
        tester.widget<TextField>(chatName).decoration!.hintText;

    /// Picks `option`, a segment or a radio, by its words.
    Future<void> choose(WidgetTester tester, String option) async {
      await tester.ensureVisible(find.text(option));
      await tester.tap(find.text(option));
      await tester.pumpAndSettle();
    }

    /// Types `name` for the chat to make.
    Future<void> typeName(WidgetTester tester, String name) async {
      await tester.ensureVisible(chatName);
      await tester.enterText(chatName, name);
      await tester.pump();
    }

    /// Picks `label` in the menu `menu`.
    Future<void> pick(WidgetTester tester, Finder menu, String label) async {
      await tester.ensureVisible(menu);
      await tester.tap(menu);
      await tester.pumpAndSettle();
      await tester.tap(find.text(label).last);
      await tester.pumpAndSettle();
    }

    /// Saves the form, and returns what it sent.
    Future<SaveRoutineIntent> save(TestStore t, WidgetTester tester) async {
      await tester.tap(saveButton);
      await tester.pumpAndSettle();
      return t.dispatched.whereType<SaveRoutineIntent>().single;
    }

    test("tells chats of one title apart by day, then by time", () {
      final now = DateTime(2026, 12, 3, 12);
      final choices = chatChoices(
        [
          chat("a", "Daily summary", DateTime(2026, 11, 14, 9)),
          chat("b", "Daily summary", DateTime(2026, 11, 15, 9)),
          chat("c", "Notes", DateTime(2026, 12, 3, 9, 14)),
          chat("d", "Notes", DateTime(2026, 12, 3, 10, 2)),
          chat("e", "Notes", DateTime(2026, 11, 2, 8)),
          chat("f", "Trip to Lisbon", DateTime(2025, 6, 1, 8)),
        ],
        now: now,
        locale: "en_US",
      );
      expect(choices.map((choice) => choice.label), [
        "Daily summary · Nov 14",
        "Daily summary · Nov 15",
        "Notes · Dec 3, 9:14 AM",
        "Notes · Dec 3, 10:02 AM",
        "Notes · Nov 2",
        "Trip to Lisbon",
      ]);
      expect(choices.map((choice) => choice.id), [
        "a",
        "b",
        "c",
        "d",
        "e",
        "f",
      ]);
    });

    testWidgets("a new routine posts to a new chat each time, or one picked "
        "of its home's", (tester) async {
      final now = DateTime.now();
      final chats = [
        chat("a", "Look at my notes", now),
        chat("b", "Trip to Lisbon", now),
        chat("w", "Work notes", now, home: "laptop"),
      ];
      final t = await open(tester, [], chats);
      expect(find.text("POSTING TO"), findsOneWidget);
      expect(chosen(tester), [each]);
      await choose(tester, same);
      await choose(tester, existing);
      expect(offered(tester), ["Look at my notes", "Trip to Lisbon"]);
      await pick(tester, chatMenu, "Trip to Lisbon");
      expect((await save(t, tester)).posts, inChat("b"));
    });

    testWidgets("no incognito chat is offered", (tester) async {
      final now = DateTime.now();
      await open(tester, [], [
        chat("a", "Look at my notes", now),
        chat("i", "A private matter", now, incognito: true),
      ]);
      await choose(tester, same);
      await choose(tester, existing);
      expect(offered(tester), ["Look at my notes"]);
    });

    testWidgets("another home's chats are offered on that home alone", (
      tester,
    ) async {
      final now = DateTime.now();
      final chats = [
        chat("a", "Look at my notes", now),
        chat("w", "Work notes", now, home: "laptop"),
      ];
      final t = await open(tester, [], chats);
      await choose(tester, same);
      await choose(tester, existing);
      expect(chosen(tester), [same, existing, "Look at my notes"]);
      // The home it is on already changes nothing.
      await pick(tester, homeMenu, "Cloud");
      expect(chosen(tester), [same, existing, "Look at my notes"]);
      // A chat of the home it was on can't be the new home's.
      await pick(tester, homeMenu, "Work laptop");
      expect(chosen(tester), [each]);
      // Nor does it come back with its home.
      await pick(tester, homeMenu, "Cloud");
      expect(chosen(tester), [each]);
      await pick(tester, homeMenu, "Work laptop");
      await choose(tester, same);
      await choose(tester, existing);
      expect(offered(tester), ["Work notes"]);
      final saved = await save(t, tester);
      expect((saved.home, saved.posts), ("laptop", inChat("w")));
    });

    testWidgets("an edit shows its chat, leaves it, and stays on its home", (
      tester,
    ) async {
      final chats = [
        chat("a", "Look at my notes", DateTime.now()),
        chat("b", "Trip to Lisbon", DateTime.now()),
      ];
      final edit = routine(posts: inChat("b"));
      final t = await open(tester, [edit], chats, edit: edit);
      expect(chosen(tester), [same, existing, "Trip to Lisbon"]);
      // A routine stays on its home.
      expect(tester.widget<DropdownButton<String>>(homeMenu).onChanged, isNull);
      final saved = await save(t, tester);
      expect((saved.id, saved.posts), (edit.id, null));
    });

    testWidgets("an edit moves it to a new chat each time", (tester) async {
      final chats = [chat("b", "Trip to Lisbon", DateTime.now())];
      final edit = routine(posts: inChat("b"));
      final t = await open(tester, [edit], chats, edit: edit);
      await choose(tester, each);
      expect(chosen(tester), [each]);
      expect((await save(t, tester)).posts, fresh);
    });

    const note = "This routine's previous chat was deleted.";

    testWidgets("its own new chat shows, until another is picked", (
      tester,
    ) async {
      final chats = [chat("a", "Look at my notes", DateTime.now())];
      final edit = routine(posts: own, chatDeleted: true);
      final t = await open(tester, [edit], chats, edit: edit);
      expect(chosen(tester), [same, create, ""]);
      expect(find.text(note), findsOneWidget);

      await choose(tester, existing);
      expect(chosen(tester), [same, existing, "Look at my notes"]);
      expect(offered(tester), ["Look at my notes"]);
      expect(find.text(note), findsNothing);
      expect((await save(t, tester)).posts, inChat("a"));
    });

    testWidgets("a screen reader reads the name with its note, apart from the "
        "radios", (tester) async {
      final chats = [chat("a", "Look at my notes", DateTime.now())];
      final edit = routine(posts: own, chatDeleted: true);
      await open(tester, [edit], chats, edit: edit);
      await tester.ensureVisible(chatName);
      await tester.pump();
      final field = tester.getSemantics(
        find.descendant(of: chatName, matching: find.byType(EditableText)),
      );
      expect(field.label, "Chat name (optional)\n$note");
      expect(field.childrenCount, 0);
      expect(
        tester.getSemantics(find.text(create)),
        isSemantics(label: create, isChecked: true),
      );
    });

    testWidgets("a save leaves its own new chat as it is", (tester) async {
      final edit = routine(posts: own, chatDeleted: true);
      final t = await open(tester, [edit], [], edit: edit);
      final saved = await save(t, tester);
      expect((saved.id, saved.posts), (edit.id, null));
    });

    testWidgets("one that asks for its own chat had none deleted", (
      tester,
    ) async {
      final edit = routine(posts: own);
      await open(tester, [edit], [], edit: edit);
      expect(chosen(tester), [same, ""]);
      expect(find.text(note), findsNothing);
    });

    testWidgets("a chat that a run makes while the form is open shows, and a "
        "save leaves it", (tester) async {
      final chats = [chat("a", "Look at my notes", DateTime.now())];
      final edit = routine(posts: own, chatDeleted: true);
      final t = await open(tester, [edit], chats, edit: edit);
      t.apply(RoutinesUpdate(routines: [routine(posts: inChat("a"))]));
      await tester.pump();
      expect(chosen(tester), [same, existing, "Look at my notes"]);
      expect(find.text(note), findsNothing);
      expect((await save(t, tester)).posts, isNull);
    });

    testWidgets("once the chat picked is deleted, the routine's shows again", (
      tester,
    ) async {
      final chats = [chat("a", "Look at my notes", DateTime.now())];
      final edit = routine();
      final t = await open(tester, [edit], chats, edit: edit);
      await choose(tester, same);
      await choose(tester, existing);
      expect(chosen(tester), [same, existing, "Look at my notes"]);
      t.apply(const ChatsUpdate(chats: []));
      await tester.pump();
      expect(chosen(tester), [each]);
      expect((await save(t, tester)).posts, isNull);
    });

    for (final (posts, words) in [
      (const FreshRoutineChatView(), "a new chat each time"),
      (inChat("a"), "Look at my notes"),
      (inChat("unread"), "a chat still loading"),
      (own, "a new chat just for this routine"),
      (
        const OwnRoutineChatView(name: "Plants"),
        'a new chat just for this routine, "Plants"',
      ),
    ]) {
      testWidgets("its row reads in $words", (tester) async {
        final chats = [chat("a", "Look at my notes", DateTime.now())];
        await show(tester, [routine(posts: posts)], chats);
        final line = find.textContaining(", in ");
        final text = tester.widget<Text>(line).textSpan!.toPlainText();
        expect(text, endsWith(", in $words"));
      });
    }

    for (final (what, posts, chatDeleted) in [
      ("a chat", inChat("b"), false),
      ("a chat a first sync hasn't listed", inChat("unread"), false),
      ("its own new chat, for a deleted one", own, true),
    ]) {
      for (final enabled in [true, false]) {
        testWidgets("its switch leaves where it posts, $what, turned on: "
            "$enabled", (tester) async {
          final chats = [chat("b", "Trip to Lisbon", DateTime.now())];
          final edit = routine(
            posts: posts,
            chatDeleted: chatDeleted,
            enabled: !enabled,
          );
          final t = await show(tester, [edit], chats);
          await tester.tap(find.byType(Switch));
          await tester.pump();
          final sent = t.dispatched.whereType<SaveRoutineIntent>().single;
          expect((sent.id, sent.posts, sent.enabled), (edit.id, null, enabled));
        });
      }
    }

    testWidgets("a chat a first sync hasn't listed reads as loading until it "
        "is listed, and a save leaves it", (tester) async {
      final edit = routine(posts: inChat("unread"));
      final t = await open(tester, [edit], [], edit: edit);
      expect(chosen(tester), [same, existing, "A chat still loading"]);
      // With no other listed either, there is none to pick.
      expect(
        tester.widget<DropdownButton<ChatRoutineChatView>>(chatMenu).onChanged,
        isNull,
      );
      expect(find.text(note), findsNothing);
      // It can still be gone back to.
      await choose(tester, create);
      await choose(tester, existing);
      expect(chosen(tester), [same, existing, "A chat still loading"]);
      t.apply(
        ChatsUpdate(chats: [chat("unread", "Trip to Lisbon", DateTime.now())]),
      );
      await tester.pump();
      expect(chosen(tester), [same, existing, "Trip to Lisbon"]);
      expect((await save(t, tester)).posts, isNull);
    });

    testWidgets("a chat still loading has no row of its own beside those "
        "listed", (tester) async {
      final chats = [chat("a", "Look at my notes", DateTime.now())];
      final edit = routine(posts: inChat("unread"));
      final t = await open(tester, [edit], chats, edit: edit);
      expect(chosen(tester), [same, existing, "A chat still loading"]);
      expect(offered(tester), ["Look at my notes"]);
      await pick(tester, chatMenu, "Look at my notes");
      expect(chosen(tester), [same, existing, "Look at my notes"]);
      expect((await save(t, tester)).posts, inChat("a"));
    });

    for (final (what, posts) in [
      ("a new chat each time", fresh),
      ("a chat", inChat("a")),
      ("a chat to make", own),
      ("a chat to make, with a name", const OwnRoutineChatView(name: "Plants")),
    ]) {
      testWidgets("a save after a move away and back leaves $what", (
        tester,
      ) async {
        final chats = [chat("a", "Look at my notes", DateTime.now())];
        final edit = routine(posts: posts);
        final t = await open(tester, [edit], chats, edit: edit);
        final before = chosen(tester);
        await choose(tester, posts == fresh ? same : each);
        expect(chosen(tester), isNot(before));
        await choose(tester, posts == fresh ? each : same);
        expect(chosen(tester), before);
        expect((await save(t, tester)).posts, isNull);
      });
    }

    testWidgets("a chat that a run made shows after a move away and back", (
      tester,
    ) async {
      final chats = [chat("a", "Look at my notes", DateTime.now())];
      final edit = routine(posts: own);
      final t = await open(tester, [edit], chats, edit: edit);
      await choose(tester, each);
      await choose(tester, same);
      t.apply(RoutinesUpdate(routines: [routine(posts: inChat("a"))]));
      await tester.pump();
      expect(chosen(tester), [same, existing, "Look at my notes"]);
      expect((await save(t, tester)).posts, isNull);
    });

    for (final (what, name, typed, hints, saved) in [
      ("the message's first line", "", "", "Water the plants", null),
      ("the routine's name", "Plants", "", "Plants", null),
      ("the name typed", "Plants", " Garden ", "Plants", "Garden"),
    ]) {
      testWidgets("a new routine's chat to make is called by $what", (
        tester,
      ) async {
        final chats = [chat("a", "Look at my notes", DateTime.now())];
        final t = await open(tester, [], chats);
        await choose(tester, same);
        expect(chosen(tester), [same, create, ""]);
        expect(tester.widget<TextField>(chatName).maxLength, 60);
        // Each typed with the choice made already, for the hint to follow.
        final message = find.widgetWithText(TextField, "Message to the agent");
        await tester.enterText(message, "Water the plants\nand the herbs");
        await tester.enterText(
          find.widgetWithText(TextField, "Name (optional)"),
          name,
        );
        await typeName(tester, typed);
        expect(hint(tester), hints);
        expect(
          (await save(t, tester)).posts,
          OwnRoutineChatView(name: saved ?? hints),
        );
      });
    }

    testWidgets("a chat to make keeps its name while others are looked at", (
      tester,
    ) async {
      final chats = [
        chat("a", "Look at my notes", DateTime.now()),
        chat("b", "Trip to Lisbon", DateTime.now()),
      ];
      await open(tester, [], chats);
      await choose(tester, same);
      await typeName(tester, "Garden");
      await choose(tester, existing);
      await pick(tester, chatMenu, "Trip to Lisbon");
      // The radio chosen already changes nothing.
      await choose(tester, existing);
      await choose(tester, each);
      await choose(tester, same);
      expect(chosen(tester), [same, existing, "Trip to Lisbon"]);
      await choose(tester, create);
      expect(chosen(tester), [same, create, "Garden"]);
    });

    for (final (what, typed, saved) in [
      ("left as it was", ["Herbs", "Garden "], null),
      ("changed", ["Herbs"], "Herbs"),
      // It gets the name that the empty field shows.
      ("cleared", [""], "Water the plants"),
    ]) {
      testWidgets("a named chat to make is saved by its name, $what", (
        tester,
      ) async {
        final edit = routine(posts: const OwnRoutineChatView(name: "Garden"));
        final chats = [chat("a", "Look at my notes", DateTime.now())];
        final t = await open(tester, [edit], chats, edit: edit);
        expect(chosen(tester), [same, create, "Garden"]);
        for (final name in typed) {
          await typeName(tester, name);
        }
        expect(chosen(tester), [same, create, typed.last]);
        expect(hint(tester), "Water the plants");
        final posts = (await save(t, tester)).posts;
        expect(posts, saved == null ? null : OwnRoutineChatView(name: saved));
      });
    }

    testWidgets("a chat to make with no name is the message's to name, "
        "whatever the routine's", (tester) async {
      final edit = routine(name: "Plants", posts: own);
      final t = await show(tester, [edit], []);
      await tester.tap(find.text("Plants"));
      await tester.pumpAndSettle();
      expect(hint(tester), "Water the plants");
      await typeName(tester, "Garden");
      await typeName(tester, " ");
      final saved = await save(t, tester);
      expect((saved.name, saved.posts), ("Plants", null));
    });

    testWidgets("a home with no chats offers only one to make", (tester) async {
      const first = "The routine's first run makes the chat.";
      await open(tester, [], []);
      expect(find.text(first), findsNothing);
      await choose(tester, same);
      expect(chosen(tester), [same, ""]);
      expect(find.text(existing), findsNothing);
      expect(find.text(first), findsOneWidget);
    });

    testWidgets("a chat to make stays so on another home", (tester) async {
      await open(tester, [], [
        chat("a", "Look at my notes", DateTime.now()),
        chat("w", "Work notes", DateTime.now(), home: "laptop"),
      ]);
      await choose(tester, same);
      await typeName(tester, "Garden");
      await pick(tester, homeMenu, "Work laptop");
      expect(chosen(tester), [same, create, "Garden"]);
    });

    // Its home writes it without the deleted chat then, so nothing says any
    // more that one was deleted.
    testWidgets("one whose chat was deleted still posts in a new chat just "
        "for it once switched off, on the fake", (tester) async {
      final (store, chat) = (await tester.runAsync(() async {
        final store = startFake("signed_in");
        await until(
          () =>
              store.chats.value.isNotEmpty &&
              store.homes.value.any((home) => home.kind == HomeKind.cloud),
        );
        final cloud = store.homes.value.firstWhere(
          (home) => home.kind == HomeKind.cloud,
        );
        final chat = store.chats.value.firstWhere((c) => c.home == cloud.id);
        store.dispatch(
          SaveRoutineIntent(
            home: cloud.id,
            schedule: const CronScheduleView(expr: "0 9 * * *", tz: "UTC"),
            prompt: "Water the plants",
            posts: inChat(chat.id),
            enabled: true,
            auto: false,
          ),
        );
        await until(() => store.routines.value.length == 1);
        return (store, chat);
      }))!;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: RoutinesPage(store: store, onChat: (_) {}),
        ),
      );
      expect(find.textContaining(", in ${chat.title}"), findsOneWidget);
      store.dispatch(DeleteIntent(chat: chat.id));
      final row = find.textContaining(", in a new chat just for this routine");
      await untilShown(tester, row);

      /// Opens the form, which shows the own chat, and the note if `noted`.
      Future<void> form({required bool noted}) async {
        await tester.tap(find.text("Water the plants"));
        await untilShown(tester, posting);
        expect(chosen(tester), [same, create, ""]);
        expect(find.text(note), noted ? findsOneWidget : findsNothing);
        // A spinner on the page may keep it from settling.
        Navigator.of(tester.element(posting)).pop();
        await drawUntil(tester, () => posting.evaluate().isEmpty);
      }

      await form(noted: true);
      await tester.tap(find.byType(Switch));
      await drawUntil(tester, () {
        final routine = store.routines.value.single;
        return !routine.enabled && !routine.pending;
      });
      expect(row, findsOneWidget);
      await form(noted: false);
    });
  });

  group("what a routine really did, on the fake", () {
    /// Each routine's line, by its prompt, once the fake has its routines.
    Future<(ClientStore, Map<String, String>)> lines(String scenario) async {
      final store = startFake(scenario);
      await until(
        () => store.settings.value != null && store.routines.value.isNotEmpty,
      );
      final read = {
        for (final r in store.routines.value)
          r.prompt: RoutineState.of(r).line(r, "Cloud"),
      };
      return (store, read);
    }

    test("says a routine waits for you, in its run's chat", () async {
      final (store, read) = await lines("routine_waits");
      expect(
        read["What's the date today?"],
        startsWith("Waiting for you since "),
      );
      // It posts to a new chat each run: the line names the run's.
      final routine = store.routines.value.single;
      expect(routine.posts, const FreshRoutineChatView());
      await until(
        () => store.chats.value.any((c) => c.run == RunView.waitingApproval),
      );
      final waiting = store.chats.value.firstWhere(
        (c) => c.run == RunView.waitingApproval,
      );
      expect(routine.waiting!.chat, waiting.id);
      // It ran once, so the page says nothing of approvals: its line says
      // its run waits.
      expect(asksFirst(store.settings.value, store.routines.value), isFalse);
    });

    test("says what becomes of missed routines", () async {
      final (_, read) = await lines("routine_missed");
      // The one that's on runs once the cloud home wakes.
      expect(read["Water the plants"], isNot(startsWith("Missed")));
      expect(
        read["Call Mom"],
        matches(r"^Missed .+\. The routine won't run\.$"),
      );
    });
  });

  group("a routine of the cloud home, on the fake", () {
    /// The fake in `scenario`, with an enabled routine on Cloud.
    Future<ClientStore> start(String scenario) async {
      final store = startFake(scenario);
      await until(
        () =>
            store.settings.value != null &&
            store.homes.value.any((home) => home.kind == HomeKind.cloud),
      );
      final cloud = store.homes.value.firstWhere(
        (home) => home.kind == HomeKind.cloud,
      );
      store.dispatch(
        SaveRoutineIntent(
          home: cloud.id,
          schedule: const CronScheduleView(expr: "0 9 * * *", tz: "UTC"),
          prompt: "Water the plants",
          posts: const FreshRoutineChatView(),
          enabled: true,
          auto: false,
        ),
      );
      await until(() => store.routines.value.length == 1);
      return store;
    }

    test("runs by hand, and once it is off, tries it", () async {
      final store = await start("signed_in");
      RoutineView routine() => store.routines.value.single;
      expect(switchLabel(routine()), "On");
      final id = routine().id;
      final chats = store.chats.value.length;
      store.dispatch(RunRoutineIntent(id: id));
      await until(() => routine().lastRun != null);
      expect(RoutineState.of(routine()), RoutineState.ran);
      await until(() => store.chats.value.length == chats + 1);

      final errors = <String>[];
      final listening = store.errors.listen((e) => errors.add(e.message));
      addTearDown(listening.cancel);
      store.dispatch(
        SaveRoutineIntent(
          id: id,
          home: routine().home,
          schedule: routine().schedule,
          prompt: routine().prompt,
          enabled: false,
          auto: routine().auto,
        ),
      );
      await until(() => !routine().enabled);
      expect(switchLabel(routine()), "Off");
      // A try runs in a new chat, as a run does, but counts as no run.
      final lastRun = routine().lastRun;
      store.dispatch(RunRoutineIntent(id: id));
      await until(() => store.chats.value.length == chats + 2);
      await until(() => !routine().running);
      expect(routine().lastRun, lastRun);
      expect(errors, isEmpty);
    });

    test("waits for a device while the key isn't left", () async {
      final store = await start("deposit_failed");
      RoutineView routine() => store.routines.value.single;
      await until(() => routine().waitsForDevice);
      expect(RoutineState.of(routine()), RoutineState.waits);
    });
  });
}
