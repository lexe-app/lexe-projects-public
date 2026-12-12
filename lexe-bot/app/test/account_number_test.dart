// An account number is shown in groups, `1234 567 894`, and leaves the app
// bare, `1234567894`: by "Copy", by "Copy both", and by a selection.

import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/route/signed_out.dart' show RecoveryCodePage;
import 'package:lexe_bot/style.dart' show Fonts, LxTheme;
import 'package:lexe_bot/widget/components.dart'
    show AccountNumber, bareAccountNumber;

import 'fixtures.dart';

const grouped = "1234 567 894";
const bare = "1234567894";

/// Records what the app copies, as the test's clipboard.
List<String> recordCopies(WidgetTester tester) {
  final copied = <String>[];
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    SystemChannels.platform,
    (call) async {
      if (call.method == "Clipboard.setData") {
        copied.add((call.arguments as Map)["text"] as String);
      }
      return null;
    },
  );
  addTearDown(
    () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      null,
    ),
  );
  return copied;
}

/// Selects all of the account number shown, and copies it as the keyboard's
/// shortcut or the menu's "Copy" would.
Future<void> copySelection(WidgetTester tester) async {
  final editable = tester.state<EditableTextState>(
    find.descendant(
      of: find.byType(AccountNumber),
      matching: find.byType(EditableText),
    ),
  );
  editable.selectAll(SelectionChangedCause.keyboard);
  editable.copySelection(SelectionChangedCause.keyboard);
  await tester.pump();
}

void main() {
  test("the bare form drops the spaces, and keeps a bare number", () {
    expect(bareAccountNumber(grouped), bare);
    expect(bareAccountNumber(bare), bare);
  });

  testWidgets("draws the groups as wide as spaces, and reads them", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final style = Fonts.fontUI.copyWith(
      fontSize: Fonts.size500,
      fontFeatures: [Fonts.featTabularNumbers],
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              AccountNumber(grouped, style: style),
              // Selectable too, which leaves the same room for a caret.
              SelectableText(grouped, style: style),
            ],
          ),
        ),
      ),
    );
    final drawn = tester.getSize(find.byType(AccountNumber)).width;
    final typed = tester.getSize(find.byType(SelectableText).last).width;
    expect(drawn, moreOrLessEquals(typed, epsilon: 0.5));
    expect(find.bySemanticsLabel(grouped), findsWidgets);
    semantics.dispose();
  });

  testWidgets("the recovery code page shows it grouped and copies it bare", (
    tester,
  ) async {
    final copied = recordCopies(tester);
    const code = "ABCD EFGH IJKL MNOP";
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: RecoveryCodePage(
          store: TestStore().store,
          account: grouped,
          code: code,
          email: null,
        ),
      ),
    );
    final shown = tester.widget<AccountNumber>(find.byType(AccountNumber));
    expect(shown.number, grouped);

    await tester.tap(find.text("Copy both"));
    await tester.pump();
    expect(copied.single, startsWith("Account number: $bare\n"));

    await copySelection(tester);
    expect(copied.last, bare);
  });

  testWidgets("Settings shows it grouped and copies it bare", (tester) async {
    final copied = recordCopies(tester);
    final t = TestStore()..signIn();
    await tester.pumpWidget(
      AppearanceScope(
        appearance: Appearance(ThemeMode.system),
        child: MaterialApp(
          theme: LxTheme.light(),
          home: SettingsPage(store: t.store, onChat: (_) {}),
        ),
      ),
    );
    final shown = tester.widget<AccountNumber>(find.byType(AccountNumber));
    expect(shown.number, readyAccount.number);

    await tester.tap(find.byTooltip("Copy"));
    await tester.pump();
    expect(copied, [bareAccountNumber(readyAccount.number)]);

    await copySelection(tester);
    expect(copied.last, "1234567894");
  });
}
