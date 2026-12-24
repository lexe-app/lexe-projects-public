// A chat's lock, which is beside the open chat's title, where it opens "Who
// can read this chat", and never on a row of the chat list.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatUpdate,
        DirectEnclaveCheckView,
        HomeKind,
        HomesUpdate,
        PrivacyLevelView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatHeader;
import 'package:lexe_bot/route/verification.dart' show verificationIntro;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/panes.dart' show SectionPanes;

import 'fake.dart' show startFake, untilShown;
import 'fixtures.dart';

/// Signed in, with chat `a` open on Cloud at `level`, Cloud's way to the
/// models at TEE, and the chat's header shown.
Future<TestStore> pumpHeader(
  WidgetTester tester,
  PrivacyLevelView? level,
) async {
  final t = TestStore()..signIn();
  t.apply(
    HomesUpdate(
      homes: [
        homeAt(HomeKind.cloud, PrivacyLevelView.tee),
        homeAt(HomeKind.machine, null),
      ],
    ),
  );
  t.apply(ChatUpdate(chat: chatAt(level)));
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: ChatHeader(store: t.store, chat: t.store.chat.value),
      ),
    ),
  );
  return t;
}

/// The lock beside the title, and the pencil.
final lock = find.ancestor(
  of: find.byIcon(LxIcons.lock),
  matching: find.byType(IconButton),
);
final pencil = find.ancestor(
  of: find.byIcon(LxIcons.edit),
  matching: find.byType(IconButton),
);

const sheetTitle = "Who can read this chat";

void main() {
  testWidgets("no row of the chat list has a lock, and each chat's own lock "
      "says who can read it, on the fake", (tester) async {
    tester.view.physicalSize =
        const Size(1280, 800) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final store = startFake("signed_in");
    await tester.pumpWidget(LexeBotApp(store: store));
    final report = find.widgetWithText(ChatTile, "Weekly report");
    await untilShown(tester, report);

    // Not even the chat on the computer, which others can read.
    final rows = find.byType(ChatTile);
    expect(rows, findsAtLeast(2));
    for (final icon in [LxIcons.lockOpen, LxIcons.lock]) {
      expect(
        find.descendant(of: rows, matching: find.byIcon(icon)),
        findsNothing,
      );
    }

    Future<void> openSheet(String chat, String readers) async {
      await tester.tap(find.widgetWithText(ChatTile, chat));
      final button = find.byTooltip("Who can read this chat: $readers");
      await untilShown(tester, button);
      await tester.tap(button);
      await tester.pump(const Duration(seconds: 1));
      expect(find.text(sheetTitle), findsOne);
      expect(find.text("$readers."), findsOne);
    }

    // The computer's chat went where it was set up to send. The computer
    // isn't paired, so what it does now isn't known.
    await openSheet("Weekly report", "You, and whoever runs the model");
    expect(
      find.text(
        "Earlier messages in this chat went from Work laptop to the model "
        "address it was set up with. Nothing was checked there.",
      ),
      findsOne,
    );
    expect(find.text("What was checked"), findsNothing);
    await tester.tap(find.widgetWithText(TextButton, "Close"));
    await tester.pump(const Duration(seconds: 1));

    // A chat on Cloud stays in the enclaves, and links to what was checked.
    await openSheet("Three days in Lisbon", "Only you");
    expect(
      find.textContaining(
        "The model runs in a hardware enclave at Tinfoil. Cloud checks that "
        "enclave before sending anything. It last checked on ",
      ),
      findsOne,
    );
    expect(
      find.text(
        "What the agent's tools read in this chat goes to the same enclave.",
      ),
      findsOne,
    );
    await tester.tap(find.text("What was checked"));
    await untilShown(
      tester,
      find.descendant(
        of: find.byType(SectionPanes),
        matching: find.text(verificationIntro),
      ),
    );
  });

  testWidgets("the header shows no lock while the chat's level is unknown", (
    tester,
  ) async {
    await pumpHeader(tester, null);
    expect(find.byIcon(LxIcons.lock), findsNothing);
    expect(find.byIcon(LxIcons.lockOpen), findsNothing);
    expect(pencil, findsOne);

    await pumpHeader(tester, PrivacyLevelView.zdr);
    expect(find.byIcon(LxIcons.lockOpen), findsOne);
  });

  testWidgets("on a phone, the lock takes taps 44 wide and tall at its drawn "
      "size, the pencil only its own, and the sheet's Close too", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await pumpHeader(tester, PrivacyLevelView.tee);
    expect(tester.getSize(lock), const Size(44, 44));
    expect(tester.getSize(find.byIcon(LxIcons.lock)), const Size.square(16));
    expect(tester.getSize(pencil), const Size(24, 20));
    expect(tester.getSize(find.byType(ChatHeader)).height, 56);
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));

    // Above the pencil, past the title's line, a tap renames nothing.
    await tester.tapAt(tester.getCenter(pencil) - const Offset(0, 16));
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(Dialog), findsNothing);

    // A tap 21 px left or right of the lock's centre opens the sheet, as on
    // a target 44 px across, and so does one above or below the line.
    final close = find.widgetWithText(TextButton, "Close");
    for (final offset in const [
      Offset(-21, 0),
      Offset(21, 0),
      Offset(0, -16),
      Offset(0, 16),
    ]) {
      await tester.tapAt(tester.getCenter(lock) + offset);
      await tester.pump(const Duration(seconds: 1));
      expect(find.text(sheetTitle), findsOne, reason: "a tap at $offset");
      expect(tester.getSize(close).height, greaterThanOrEqualTo(44));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
      await tester.tap(close);
      await tester.pump(const Duration(seconds: 1));
    }

    // The pencil keeps its taps, up to its edge beside the lock.
    await tester.tapAt(tester.getTopLeft(pencil) + const Offset(1, 10));
    await tester.pump(const Duration(seconds: 1));
    expect(find.text(sheetTitle), findsNothing);
    expect(find.byType(Dialog), findsOne);
    semantics.dispose();
  });

  testWidgets(
    "on a desktop, the lock is as small as the pencil",
    (tester) async {
      await pumpHeader(tester, PrivacyLevelView.tee);
      expect(tester.getSize(lock), tester.getSize(pencil));
      expect(tester.getSize(pencil), const Size(24, 20));
    },
    variant: TargetPlatformVariant.desktop(),
  );

  testWidgets("the sheet follows the chat's level and home while open", (
    tester,
  ) async {
    final t = await pumpHeader(tester, PrivacyLevelView.tee);
    await tester.tap(lock);
    await tester.pump(const Duration(seconds: 1));
    expect(find.text("Only you."), findsOne);

    // Cloud now calls its provider directly.
    t.apply(
      HomesUpdate(
        homes: [
          homeAt(
            HomeKind.cloud,
            PrivacyLevelView.unchecked,
            enclave: const DirectEnclaveCheckView(),
          ),
        ],
      ),
    );
    await tester.pump();
    expect(
      find.text(
        "The model ran in a hardware enclave at Tinfoil. Cloud now sends to "
        "its provider directly, so this chat can't go on there. Start a new "
        "chat to go on.",
      ),
      findsOne,
    );

    // The chat's own level changes.
    t.apply(ChatUpdate(chat: chatAt(PrivacyLevelView.unchecked)));
    await tester.pump();
    expect(find.text("You, and whoever runs the model."), findsOne);
    expect(
      find.text(
        "Cloud sends this chat to the model address it was set up with. "
        "Nothing was checked there.",
      ),
      findsOne,
    );
  });
}
