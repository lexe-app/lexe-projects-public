import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp, SessionGate;
import 'package:lexe_bot/file_edit.dart' show FileEdit, FileEditHost;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/credits.dart' show openCredits;
import 'package:lexe_bot/route/debug.dart' show openDebug;
import 'package:lexe_bot/route/delete_account.dart' show confirmDeleteAccount;
import 'package:lexe_bot/route/files.dart' show FilesPage, openFilesPage;
import 'package:lexe_bot/route/routines.dart' show openRoutines;
import 'package:lexe_bot/route/settings.dart' show openSettings;
import 'package:lexe_bot/route/signed_out.dart' show confirmSignOut;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/about.dart' show ZonePicker;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/blocks.dart'
    show MessageAction, showMessageActions;
import 'package:lexe_bot/widget/chats.dart' show chooseExport, renameChat;
import 'package:lexe_bot/widget/components.dart' show confirmForGood, openPage;
import 'package:lexe_bot/widget/connections.dart' show confirmDisconnect;
import 'package:lexe_bot/widget/feedback.dart' show shareFeedback;
import 'package:lexe_bot/widget/file_edit.dart' show askAboutNewer;
import 'package:lexe_bot/widget/homes.dart'
    show showPairDialog, showRemoveHomeDialog;
import 'package:lexe_bot/widget/level.dart' show showWhoCanRead;
import 'package:lexe_bot/widget/mailed_code.dart' show showMailedCode;
import 'package:lexe_bot/widget/model_switch.dart' show ModelSwitchWarning;
import 'package:lexe_bot/widget/models.dart' show openModelPrices;

import 'composer_test.dart' show pumpComposer, tapPaperclip;
import 'email_setting_test.dart' as email;
import 'fixtures.dart'
    show
        TestStore,
        chatAt,
        chatSummary,
        chatView,
        homes,
        replyBlock,
        textFile,
        userBlock;
import 'phone_width_test.dart' show phone, routinesPage;
import 'report_test.dart' show openReport;
import 'settings_fixture.dart' show overviewSettings;

typedef OpenDialog = Future<void> Function(WidgetTester tester, TestStore t);

final _alert = find.byType(AlertDialog).last;

Future<void> _open(
  WidgetTester tester,
  Future<void> Function(BuildContext) open,
) async {
  late BuildContext context;
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      darkTheme: LxTheme.dark(),
      home: Scaffold(
        body: Builder(
          builder: (buildContext) {
            context = buildContext;
            return const SizedBox.shrink();
          },
        ),
      ),
    ),
  );
  unawaited(open(context));
  await tester.pumpAndSettle();
}

Future<void> _press(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pump();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

Future<void> _removeHome(WidgetTester tester, TestStore t) async {
  final machine = homes.last;
  t.apply(
    rs.HomesUpdate(
      homes: [
        homes.first,
        _home(
          machine,
          deletion: const rs.DeletionView(
            warning:
                "Removing this computer stops lexe.bot from using it. "
                "Its files stay on the computer. Routines set to run on "
                "this computer will no longer run.",
          ),
        ),
      ],
    ),
  );
  await _open(
    tester,
    (context) => showRemoveHomeDialog(context, t.store, machine.id),
  );
}

Future<void> _removeEmail(WidgetTester tester, TestStore t) async {
  t.apply(overviewSettings());
  t.apply(
    rs.SessionUpdate(
      session: rs.ReadySessionView(
        account: email.account(email: "me@example.com"),
      ),
    ),
  );
  await tester.pumpWidget(LexeBotApp(store: t.store));
  final context = tester.element(find.byType(SessionGate));
  unawaited(openSettings(context, t.store, onChat: (_) {}, email: true));
  await tester.pumpAndSettle();
  await _press(tester, find.text("Remove"));
}

class _FileEditHost implements FileEditHost {
  @override
  Never noSuchMethod(Invocation invocation) => throw UnsupportedError(
    "The dialog should not call ${invocation.memberName}",
  );
}

Future<void> _changedFile(WidgetTester tester, TestStore t) async {
  final edit = FileEdit(store: t.store, host: _FileEditHost())
    ..start(homes.first, textFile("The file's text"), "notes.txt");
  addTearDown(edit.dispose);
  await _open(
    tester,
    (context) => askAboutNewer(context, edit, rs.Newer.changed),
  );
}

rs.HomeView _home(
  rs.HomeView home, {
  rs.DeletionView? deletion,
  rs.HomeFilesView? files,
}) => rs.HomeView(
  id: home.id,
  name: home.name,
  kind: home.kind,
  selected: home.selected,
  state: home.kind == rs.HomeKind.cloud
      ? const rs.OnlineHomeState(computer: rs.ComputerView.ready)
      : home.state,
  files: files ?? home.files,
  memory: home.memory,
  secrets: home.secrets,
  connections: home.connections,
  connectors: home.connectors,
  connect: home.connect,
  newChat: home.newChat,
  deletion: deletion,
  sharesFiles: files != null,
);

void _listFiles(TestStore t) {
  t.apply(
    rs.HomesUpdate(
      homes: [
        _home(
          homes.first,
          files: const rs.HomeFilesView(
            changesFiles: true,
            hasTrash: false,
            folder: rs.FolderView(
              path: "",
              state: rs.ListedFolderState(
                entries: [
                  rs.FileEntryView(
                    name: "notes.txt",
                    kind: rs.FileKind.file,
                    size: 12,
                    kept: false,
                    hidden: false,
                  ),
                ],
                more: false,
                readOnly: false,
              ),
              trashes: false,
            ),
          ),
        ),
      ],
    ),
  );
}

Future<void> _fileAction(WidgetTester tester, TestStore t, String label) async {
  _listFiles(t);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: FilesPage(store: t.store),
    ),
  );
  await _press(tester, find.byTooltip("More for notes.txt"));
  await _press(tester, find.text(label));
}

Future<void> _effect(WidgetTester tester, TestStore t) async {
  t.openChat([
    userBlock("1", "Send the mail"),
    for (var i = 0; i < 6; i++)
      rs.Block(
        key: "effect-$i",
        at: 2,
        content: rs.EffectBlockContent(
          node: "effect-$i",
          what: "Sent a message to everyone on the list.",
          detail: "{}",
        ),
      ),
    replyBlock("2", "Done"),
  ]);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: ChatPane(store: t.store)),
    ),
  );
  await tester.pumpAndSettle();
  final message = find.text("Send the mail");
  await tester.scrollUntilVisible(
    message.hitTestable(),
    100,
    scrollable: find
        .descendant(
          of: find.byType(BlockListView),
          matching: find.byType(Scrollable),
        )
        .first,
  );
  await tester.longPress(message.hitTestable());
  await tester.pumpAndSettle();
  await _press(tester, find.text("Go back to before this message"));
}

Future<void> _routine(
  WidgetTester tester,
  TestStore t, {
  rs.RoutineChatView? edit,
  List<rs.ChatSummary> chats = const [],
}) async {
  final t = await routinesPage(tester, [if (edit != null) _edited(edit)]);
  t.apply(rs.ChatsUpdate(chats: chats));
  await _press(
    tester,
    edit == null ? find.byTooltip("New routine") : find.text(_prompt),
  );
}

const _prompt = "Sort my Downloads into folders";

/// A routine that posts as `posts`, its earlier chat deleted if it is to have
/// another.
rs.RoutineView _edited(rs.RoutineChatView posts) => rs.RoutineView(
  id: "routine",
  home: "cloud",
  schedule: const rs.CronScheduleView(expr: "0 17 * * 5", tz: "UTC"),
  prompt: _prompt,
  name: "Downloads",
  posts: posts,
  chatDeleted: posts is rs.OwnRoutineChatView,
  enabled: true,
  done: false,
  auto: false,
  pending: false,
  running: false,
  waitsForDevice: false,
);

Future<void> _keyboard(WidgetTester tester, Finder field, double inset) async {
  await tester.ensureVisible(field);
  await tester.showKeyboard(field);
  tester.view.viewInsets = FakeViewPadding(bottom: inset);
  await tester.pumpAndSettle();
  final editable = find.descendant(
    of: field,
    matching: find.byType(EditableText),
  );
  expect(tester.widget<EditableText>(editable).focusNode.hasFocus, isTrue);
  final rect = tester.getRect(editable);
  for (final edge in [const Alignment(0, -0.95), const Alignment(0, 0.95)]) {
    expect(
      editable.hitTestable(at: edge),
      findsOneWidget,
      reason: "Focused field at $rect is clipped near $edge",
    );
  }
  expect(
    tester.getBottomLeft(editable).dy,
    lessThanOrEqualTo(tester.view.physicalSize.height - inset),
  );
}

Future<void> _actions(WidgetTester tester, Finder dialog) async {
  final buttons = find.descendant(
    of: dialog,
    matching: find.byWidgetPredicate(
      (widget) =>
          widget is ButtonStyleButton ||
          widget is IconButton ||
          widget is ListTile ||
          widget is FilterChip ||
          widget is DropdownButton,
    ),
  );
  expect(buttons, findsWidgets);
  for (var i = 0; i < buttons.evaluate().length; i++) {
    final button = buttons.at(i);
    await tester.ensureVisible(button);
    await tester.pumpAndSettle();
    expect(
      button.hitTestable(),
      findsOneWidget,
      reason: "${button.evaluate().single.widget}",
    );
  }
  expect(tester.takeException(), isNull);
}

void _check(
  String name,
  OpenDialog open,
  Finder dialog, {
  required Size size,
  required double inset,
  bool hasField = false,
}) {
  final dimensions = "${size.width.toInt()}x${size.height.toInt()}";
  testWidgets(
    "$name at largest text ($dimensions)",
    (tester) async {
      await phone(tester, size: size);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await open(tester, TestStore()..signIn());
      expect(dialog, findsOneWidget);
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      if (hasField) {
        final fields = find.descendant(
          of: dialog,
          matching: find.byType(TextField),
        );
        expect(fields, findsWidgets);
        for (var i = 0; i < fields.evaluate().length; i++) {
          await _keyboard(tester, fields.at(i), inset);
        }
      }
      await _actions(tester, dialog);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );
}

/// The app's alerts: each one's name, what opens it, and whether it has a
/// field.
final alerts = <(String, OpenDialog, bool)>[
  (
    "destructive confirmation",
    (tester, t) => _open(
      tester,
      (context) => confirmForGood(
        context,
        title: "Discard this shared draft?",
        body: "This draft and everything attached to it will be removed.",
        cancel: "Keep editing",
        action: "Discard",
      ),
    ),
    false,
  ),
  (
    "sign out",
    (tester, t) => _open(tester, (context) => confirmSignOut(context, t.store)),
    false,
  ),
  ("remove Work laptop", _removeHome, true),
  (
    "pair a computer",
    (tester, t) => _open(
      tester,
      (context) => showPairDialog(context, t.store, homes.last.id),
    ),
    true,
  ),
  ("remove email", _removeEmail, true),
  (
    "delete account",
    (tester, t) =>
        _open(tester, (context) => confirmDeleteAccount(context, t.store)),
    true,
  ),
  (
    "show a mailed code",
    (tester, t) async {
      final code = ValueNotifier("1234-5678");
      addTearDown(code.dispose);
      await _open(tester, (context) => showMailedCode(context, code));
    },
    false,
  ),
  (
    "disconnect an account",
    (tester, t) => _open(
      tester,
      (context) => confirmDisconnect(
        context,
        "cloud",
        const rs.ConnectionView(
          id: "connection",
          provider: rs.ConnectionProvider.google,
          address: "person@example.com",
          grants: [rs.Grant.mail],
          state: rs.ConnectedConnectionState(),
          alsoOn: ["Work laptop", "Another computer"],
        ),
        (_) {},
      ),
    ),
    false,
  ),
  (
    "who can read",
    (tester, t) => _open(
      tester,
      (context) => showWhoCanRead(
        context,
        t.store,
        chatAt(rs.PrivacyLevelView.tee),
        rs.PrivacyLevelView.tee,
      ),
    ),
    false,
  ),
  (
    "rename chat",
    (tester, t) => _open(
      tester,
      (context) => renameChat(context, (_) {}, chatView.id, "A garden plan"),
    ),
    true,
  ),
  (
    "export chat",
    (tester, t) => _open(
      tester,
      (context) => chooseExport(context, (_, _) async {}, chatView.id),
    ),
    false,
  ),
  ("new routine", _routine, true),
  (
    "edit routine",
    (tester, t) => _routine(tester, t, edit: const rs.FreshRoutineChatView()),
    true,
  ),
  (
    "edit a routine in a chat",
    (tester, t) => _routine(
      tester,
      t,
      edit: rs.ChatRoutineChatView(id: chatView.id),
      chats: [chatSummary(chatView.id, "My reading list for the summer")],
    ),
    true,
  ),
  (
    "edit a routine in a chat still loading",
    (tester, t) => _routine(
      tester,
      t,
      edit: const rs.ChatRoutineChatView(id: "unlisted"),
      chats: [chatSummary(chatView.id, "My reading list for the summer")],
    ),
    true,
  ),
  (
    "edit a routine whose chat was deleted",
    (tester, t) => _routine(
      tester,
      t,
      edit: const rs.OwnRoutineChatView(),
      chats: [chatSummary(chatView.id, "My reading list for the summer")],
    ),
    true,
  ),
  (
    "edit a routine on a home with no chats",
    (tester, t) => _routine(tester, t, edit: const rs.OwnRoutineChatView()),
    true,
  ),
  ("report reply", (tester, t) async => openReport(tester), true),
  (
    "share feedback",
    (tester, t) => _open(
      tester,
      (context) => shareFeedback(
        context,
        t.store.sendFeedback!,
        chat: (id: chatView.id, title: chatView.title, held: false),
      ),
    ),
    true,
  ),
  ("rewind past effects", _effect, false),
  ("file changed", _changedFile, false),
  ("share a file", (tester, t) => _fileAction(tester, t, "Share"), false),
  ("rename file", (tester, t) => _fileAction(tester, t, "Rename"), true),
];

void main() {
  for (final (size, inset) in [
    (const Size(320, 568), 346.0),
    (const Size(390, 844), 336.0),
  ]) {
    void check(
      String name,
      OpenDialog open,
      Finder dialog, {
      bool hasField = false,
    }) {
      _check(name, open, dialog, size: size, inset: inset, hasField: hasField);
    }

    for (final (name, open, hasField) in alerts) {
      check(name, open, _alert, hasField: hasField);
    }
    check(
      "switch model",
      (tester, t) => _open(
        tester,
        (context) => showDialog<void>(
          context: context,
          builder: (_) => const ModelSwitchWarning(
            name: "A model with a long name",
            level: rs.PrivacyLevelView.unchecked,
            sharedMemory: true,
          ),
        ),
      ),
      find.byType(Dialog),
    );
    check("choose an attachment source", (tester, _) async {
      await pumpComposer(tester);
      await tapPaperclip(tester);
      await tester.pumpAndSettle();
    }, find.byType(BottomSheet));
    check(
      "message actions",
      (tester, _) => _open(
        tester,
        (context) => showMessageActions(context, [
          for (final label in [
            "Copy message",
            "Edit this message",
            "Go back to before this message",
            "New chat from here",
            "Report reply",
          ])
            MessageAction(label: label, icon: Icons.check, onPressed: () {}),
        ]),
      ),
      find.byType(BottomSheet),
    );
    // Flutter's date and time pickers overflow at this scale on small screens.
  }

  const window = Size(900, 700);
  final page = find.byType(Dialog);
  for (final (name, open, hasField) in <(String, OpenDialog, bool)>[
    (
      "Credits page",
      (tester, t) => _open(tester, (context) => openCredits(context, t.store)),
      false,
    ),
    (
      "Files page",
      (tester, t) {
        _listFiles(t);
        return _open(tester, (context) => openFilesPage(context, t.store));
      },
      false,
    ),
    (
      "Routines page",
      (tester, t) => _open(
        tester,
        (context) => openRoutines(context, t.store, onChat: (_) {}),
      ),
      false,
    ),
    (
      "Debug page",
      (tester, t) => _open(
        tester,
        (context) => openDebug(context, t.store, onNewChat: () {}),
      ),
      false,
    ),
    (
      "Model prices page",
      (tester, _) => _open(
        tester,
        (context) => openModelPrices(context, const [
          rs.ModelView(
            id: "model",
            name: "A model with a long name",
            default_: true,
            relativeCost: null,
            seesImages: false,
            level: rs.PrivacyLevelView.tee,
          ),
        ]),
      ),
      false,
    ),
    (
      "Country and time zone picker page",
      (tester, _) => _open(
        tester,
        (context) => openPage(
          context,
          (inDialog) => ZonePicker(
            title: "Time zone",
            groups: const [
              (heading: null, names: ["New York", "London"]),
            ],
            selected: "London",
            hint: "Search time zones",
            inDialog: inDialog,
            onPick: (_) {},
          ),
        ),
      ),
      true,
    ),
  ]) {
    _check(name, open, page, size: window, inset: 336, hasField: hasField);
  }
}
