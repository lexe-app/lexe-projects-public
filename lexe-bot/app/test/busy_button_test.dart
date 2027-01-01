// Buttons that show their work in progress, in the app's font. These tests
// live apart from the others because the font stays loaded.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;
import 'package:lexe_bot/widget/components.dart'
    show InCard, Spinner, busyButton, smallButtonOf;
import 'package:lexe_bot/widget/payment.dart' show CreditButton, Look;

import 'fixtures.dart' show TestStore, chatView;
import 'phone_width_test.dart' show lines, phone;
import 'readable_text.dart' show minimumTextContrast, textContrast;
import 'snapshot_test.dart' show mount, share;

/// The fill behind `button`'s label, over the page.
Color fillOf(WidgetTester tester, Finder button, LxPalette p) {
  final material = tester.widget<Material>(
    find.descendant(of: button, matching: find.byType(Material)).first,
  );
  return Color.alphaBlend(material.color ?? Colors.transparent, p.background);
}

Color labelOf(WidgetTester tester, String label) =>
    tester.renderObject<RenderParagraph>(find.text(label)).text.style!.color!;

/// Checks the frame that shows `label` and the ones after it.
Future<void> expectBusy(
  WidgetTester tester,
  Finder button,
  String label,
  LxPalette p,
) async {
  for (var frame = 0; frame < 6; frame++) {
    final fill = fillOf(tester, button, p);
    final ratio = textContrast(labelOf(tester, label), fill);
    expect(
      ratio,
      greaterThanOrEqualTo(minimumTextContrast),
      reason: "$label in frame $frame",
    );
    final spinner = find.descendant(
      of: button,
      matching: find.byType(CircularProgressIndicator),
    );
    if (spinner.evaluate().isNotEmpty) {
      final color = tester.widget<CircularProgressIndicator>(spinner).color!;
      expect(textContrast(color, fill), greaterThanOrEqualTo(3.0));
    }
    await tester.pump(const Duration(milliseconds: 50));
  }
  expect(
    tester.getSemantics(button),
    isSemantics(
      label: label,
      isButton: true,
      hasEnabledState: true,
      isEnabled: false,
      hasTapAction: false,
    ),
  );
}

void main() {
  for (final (theme, p) in [
    (ThemeMode.light, LxPalette.light),
    (ThemeMode.dark, LxPalette.dark),
  ]) {
    test("an unusable button's label shows on its fill, ${theme.name}", () {
      final style = (theme == ThemeMode.dark ? LxTheme.dark() : LxTheme.light())
          .filledButtonTheme
          .style!;
      const disabled = {WidgetState.disabled};
      final ratio = textContrast(
        style.foregroundColor!.resolve(disabled)!,
        style.backgroundColor!.resolve(disabled)!,
      );
      expect(ratio, greaterThanOrEqualTo(3.0));
    });

    for (final (width, height) in const [(320.0, 568.0), (390.0, 844.0)]) {
      for (final scale in const [1.0, 3.12]) {
        testWidgets("Sharing… is readable on one line, ${theme.name}, "
            "${width.round()} at $scale", (tester) async {
          await phone(tester, size: Size(width, height));
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          final app = TestStore()..signIn();
          app.openChat([]);
          await mount(tester, app.store, theme: theme);
          app.apply(
            rs.ChatUpdate(
              chat: rs.ChatView(
                id: chatView.id,
                home: chatView.home,
                title: chatView.title,
                run: rs.RunView.idle,
                modelQuiet: false,
                pending: false,
                held: true,
                browser: false,
                snapshot: const rs.SnapshotReviewView(
                  id: "review",
                  text: "Hello",
                  status: rs.ReviewingSnapshotStatus(),
                  messages: [
                    rs.SnapshotMessageView(
                      id: "1",
                      speaker: "You",
                      excerpt: "Hello",
                      included: true,
                    ),
                  ],
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();
          await tester.tap(share);
          await tester.pump();

          final button = find.widgetWithText(FilledButton, "Sharing…");
          expect(
            find.descendant(of: button, matching: find.byType(Spinner)),
            findsOne,
          );
          expect(lines(tester, "Sharing…"), 1);
          final shown = tester.getRect(find.text("Sharing…"));
          expect(shown.left, greaterThanOrEqualTo(0.0));
          expect(shown.right, lessThanOrEqualTo(width));
          await expectBusy(tester, button, "Sharing…", p);

          app.dispatched.clear();
          await tester.tap(button);
          expect(app.dispatched, isEmpty);
          expect(tester.takeException(), isNull);
        });
      }
    }

    for (final look in Look.values) {
      testWidgets("a busy ${look.name} button is readable, ${theme.name}", (
        tester,
      ) async {
        await phone(tester, size: const Size(320, 568));
        Future<void> show({required bool busy}) => tester.pumpWidget(
          MaterialApp(
            theme: theme == ThemeMode.dark ? LxTheme.dark() : LxTheme.light(),
            home: Scaffold(
              body: Center(
                child: CreditButton(
                  label: "Disconnecting…",
                  onPressed: () => fail("A busy button took a press"),
                  look: look,
                  busy: busy,
                ),
              ),
            ),
          ),
        );
        await show(busy: false);
        await show(busy: true);
        final button = find.byType(CreditButton);
        await tester.tap(button);
        await expectBusy(
          tester,
          find.descendant(
            of: button,
            matching: find.bySubtype<ButtonStyleButton>(),
          ),
          "Disconnecting…",
          p,
        );
      });
    }
  }

  for (final inCard in const [false, true]) {
    for (final scale in const [1.0, 3.12]) {
      testWidgets("a small button keeps its padding while busy, "
          "${inCard ? "in a card" : "on a page"} at $scale", (tester) async {
        await phone(tester, size: const Size(320, 568));
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        Widget buttons(BuildContext context) {
          final small = smallButtonOf(context);
          return Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final style in [small, busyButton(context, small)]) ...[
                FilledButton(
                  onPressed: null,
                  style: style,
                  child: const Text("Saving…"),
                ),
                OutlinedButton(
                  onPressed: null,
                  style: style,
                  child: const Text("Deleting…"),
                ),
              ],
            ],
          );
        }

        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: Scaffold(
              body: inCard
                  ? InCard(child: Builder(builder: buttons))
                  : Builder(builder: buttons),
            ),
          ),
        );
        for (final label in const ["Saving…", "Deleting…"]) {
          final button = find.ancestor(
            of: find.text(label),
            matching: find.bySubtype<ButtonStyleButton>(),
          );
          Size padding(int index) {
            final box = tester.getSize(button.at(index));
            final text = tester.getSize(find.text(label).at(index));
            return Size(box.width - text.width, box.height - text.height);
          }

          expect(button, findsNWidgets(2));
          expect(padding(1), padding(0));
          expect(tester.getSize(button.at(1)), tester.getSize(button.at(0)));
        }
      });
    }
  }
}
