// The rows to tap on the pages that Settings opens: each is tall enough for a
// finger. These tests live apart from the others because the app's font stays
// loaded.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/components.dart' show InCard;

import 'address_text_test.dart' show largest, linesOf;
import 'fake.dart' show startFake, until;
import 'fixtures.dart' show TestStore;
import 'phone_width_test.dart' show phone;
import 'settings_fixture.dart';
import 'verification_test.dart' show enclaves, passed, proof, verification;

/// The rows to tap in the cards shown. A button has a shape of its own, so
/// it isn't one.
Iterable<Element> tappableRows() => find
    .descendant(
      of: find.byType(InCard),
      matching: find.byWidgetPredicate((w) => w is InkWell && w.onTap != null),
    )
    .evaluate()
    .where((row) {
      var button = false;
      row.visitAncestorElements((above) {
        button = above.widget is ButtonStyleButton;
        return !button && above.widget is! InCard;
      });
      return !button;
    });

/// The words in `row`, in order, without its icons.
String wordsOf(Element row) => find
    .descendant(
      of: find.byElementPredicate((element) => element == row),
      matching: find.byType(RichText),
    )
    .evaluate()
    .map((words) => (words.widget as RichText).text.toPlainText())
    .join(" ")
    .replaceAll(RegExp("[\ue000-\uf8ff]"), "")
    .trim();

/// Checks each row to tap that `page` shows.
void expectTall(String page) {
  for (final row in tappableRows()) {
    final reason = "“${wordsOf(row)}” on $page";
    expect(row.size!.height, greaterThanOrEqualTo(44), reason: reason);
  }
}

/// Whether an overview's row opens a page whose cards are Settings' own.
bool opens(rs.SettingsItem item) => switch (item) {
  rs.AccountNumberSettingsItem() ||
  rs.CreditsSettingsItem() ||
  rs.DeleteAccountSettingsItem() ||
  rs.KeepBrowserUnlockedSettingsItem() ||
  rs.LockSettingsItem() ||
  rs.MacDownloadSettingsItem() ||
  rs.NotificationsSettingsItem() ||
  rs.ShareFeedbackSettingsItem() ||
  rs.SignOutSettingsItem() => false,
  _ => true,
};

void main() {
  testWidgets("rows are tall enough to tap", (tester) async {
    const size = Size(390, 9600);
    await phone(tester, size: size);
    final store = (await tester.runAsync(() async {
      final store = startFake("connectors_connected");
      await until(
        () =>
            store.settings.value?.overview != null &&
            store.homes.value.length == 2,
      );
      return store;
    }))!;
    await showSettings(tester, store, size: size);
    await press(tester, settingsEntry);
    await walk(tester, store);
  });

  for (final width in [390.0, 320.0]) {
    for (final scale in [1.0, largest]) {
      testWidgets("Verification's rows are tall and whole at $width points and "
          "$scale×", (tester) async {
        final size = Size(width, 30000);
        await phone(tester, size: size);
        final t = TestStore()
          ..signIn()
          ..apply(
            overviewSettings(
              verification: verification(
                cloudHome: passed(proof()),
                enclaves: enclaves(),
                log: const rs.ReleaseLogView(name: "log", key: "abab"),
              ),
              rows: const [
                rs.SettingsRow(
                  item: rs.VerificationSettingsItem(),
                  label: "What this device checked",
                ),
              ],
            ),
          );
        await showSettings(tester, t.store, size: size, scale: scale);
        await press(tester, settingsEntry);
        await press(tester, row("What this device checked"));

        expectTall("Verification");
        expect(tappableRows().map(wordsOf).toSet(), {
          "Measurements",
          "Verify a host",
          "The release log",
          "Rebuild this release",
          "What this app trusts",
        });
        for (final title in ["Measurements", "What this app trusts"]) {
          for (final paragraph in tester.renderObjectList<RenderParagraph>(
            find.text(title),
          )) {
            final lines = linesOf(paragraph).map((line) => line.trim());
            expect(lines.join(" "), title, reason: "$lines");
          }
        }
        // The rows start where the words above them do.
        final left = tester.getTopLeft(find.text("Check for yourself")).dx;
        expect(tester.getTopLeft(find.text("What this app trusts")).dx, left);
      });
    }
  }
}

/// Checks each page that Settings' overview opens, and the pages of a cloud
/// home's connections, which its rows open in turn.
Future<void> walk(WidgetTester tester, ClientStore store) async {
  for (final card in store.settings.value!.overview!.cards) {
    for (final (:item, :label) in card.rows.map(
      (row) => (item: row.item, label: row.label),
    )) {
      if (!opens(item) || find.text(label).evaluate().isEmpty) continue;
      await press(tester, row(label));
      await expectPageTall(tester, label);

      final inner = item is rs.ConnectServiceSettingsItem
          ? "Cloud"
          : "Connections";
      if (find.text(inner).evaluate().isNotEmpty) {
        await press(tester, row(inner));
        await expectPageTall(tester, "$label, $inner");
        await press(tester, back);
      }
      await press(tester, back);
    }
  }
}

/// Checks the rows of the page shown and of each form that it opens in place.
Future<void> expectPageTall(WidgetTester tester, String page) async {
  expectTall(page);
  for (final label in ["Add a secret", "Connect"]) {
    final buttons = find.widgetWithText(OutlinedButton, label);
    for (var i = 0; i < buttons.evaluate().length; i++) {
      await press(tester, buttons.at(i));
      expectTall("$page, $label");
      await press(tester, find.text("Cancel").first);
    }
  }
}
