// The models' prices at each text size on a phone, in the app's font. These
// tests live apart from the others because the font stays loaded.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ModelPriceView, ModelView, PriceView, PrivacyLevelView;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/models.dart' show ModelPrices;

import 'connection_words_test.dart' show splitWords;
import 'largest_text_test.dart' show expectPlaces;
import 'models_test.dart' as priced show models;
import 'phone_width_test.dart' show phone;
import 'text_scalers.dart' show scaledBy, scalers;

const kimi = ModelView(
  id: "kimi-k3",
  name: "Kimi K3",
  default_: false,
  relativeCost: 8,
  price: ModelPriceView(
    reads: PriceView(perWords: "8.4", perTokens: "6,000"),
    recent: PriceView(perWords: "0.8", perTokens: "600"),
    writes: PriceView(perWords: "42.0", perTokens: "30,000"),
  ),
  seesImages: true,
  level: PrivacyLevelView.tee,
);
const models = [...priced.models, kimi];

/// The prices of `models` on a page `width` wide.
Future<void> showPrices(
  WidgetTester tester, {
  required double width,
  TextScaler scaler = TextScaler.noScaling,
}) async {
  await phone(tester, size: Size(width, 844));
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      builder: scaledBy(scaler),
      home: const Scaffold(
        body: SingleChildScrollView(
          padding: EdgeInsets.all(16),
          child: ModelPrices(models: models),
        ),
      ),
    ),
  );
}

/// Where each figure is, by its text.
List<(String, Rect)> figures(WidgetTester tester) => [
  for (final element in find.byType(RichText).evaluate())
    if (element.renderObject case final RenderParagraph shown
        when RegExp(r"^[\d.,]+$").hasMatch(shown.text.toPlainText()))
      (shown.text.toPlainText(), shown.localToGlobal(Offset.zero) & shown.size),
];

void main() {
  final page = find.byType(ModelPrices);

  for (final width in [320.0, 390.0, 411.0]) {
    for (final MapEntry(key: size, value: scaler) in scalers.entries) {
      testWidgets("the prices are whole and apart, ${width.round()} points "
          "wide at $size", (tester) async {
        await showPrices(tester, width: width, scaler: scaler);
        expect(tester.takeException(), isNull);
        expect(splitWords(tester, page), isEmpty);

        final shown = figures(tester);
        expect(shown, hasLength(3 * 3 * 2));
        for (final (i, (text, at)) in shown.indexed) {
          expect(at.left, greaterThanOrEqualTo(16), reason: text);
          expect(at.right, lessThanOrEqualTo(width - 16), reason: text);
          for (final (other, beside) in shown.skip(i + 1)) {
            final rows = at.intersect(beside).height;
            if (rows <= 1) continue;
            final apart = beside.left > at.left
                ? beside.left - at.right
                : at.left - beside.right;
            expect(
              apart,
              greaterThanOrEqualTo(scaler.scale(8) - 0.5),
              reason: "$text by $other",
            );
          }
        }

        // Nothing pans sideways.
        final sideways = find.descendant(
          of: page,
          matching: find.byWidgetPredicate(
            (widget) =>
                widget is Scrollable &&
                axisDirectionToAxis(widget.axisDirection) == Axis.horizontal,
          ),
        );
        expect(sideways, findsNothing);
      });

      testWidgets("a screen reader says each price with its model and kind, "
          "${width.round()} points wide at $size", (tester) async {
        final semantics = tester.ensureSemantics();
        await showPrices(tester, width: width, scaler: scaler);
        expect(
          find.bySemanticsLabel(
            "Kimi K3. "
            "Reads: 8.4 credits per 1,000 words, "
            "6,000 credits per million tokens. "
            "Recent: 0.8 credits per 1,000 words, "
            "600 credits per million tokens. "
            "Writes: 42.0 credits per 1,000 words, "
            "30,000 credits per million tokens.",
          ),
          findsOne,
        );
        expect(find.bySemanticsLabel("42.0"), findsNothing);
        semantics.dispose();
      });
    }
  }

  for (final (width, places) in const <(double, List<(String, Rect)>)>[
    (
      390,
      [
        ("Model", Rect.fromLTRB(16, 52, 178.7, 67)),
        ("Reads", Rect.fromLTRB(207.5, 52, 243.8, 67)),
        ("Recent", Rect.fromLTRB(268, 52, 308.9, 67)),
        ("Writes", Rect.fromLTRB(336.4, 52, 374, 67)),
        ("DeepSeek V4.1 Flash 1214", Rect.fromLTRB(16, 83, 178.7, 119)),
        ("1.3", Rect.fromLTRB(221.2, 83, 243.8, 101)),
        ("900", Rect.fromLTRB(219.7, 101, 243.8, 116)),
        ("Kimi K3", Rect.fromLTRB(16, 184, 178.7, 202)),
        ("42.0", Rect.fromLTRB(342, 184, 374, 202)),
        ("30,000", Rect.fromLTRB(330.4, 202, 374, 217)),
        ("credits per 1,000 words*", Rect.fromLTRB(194.7, 244.2, 374, 259.2)),
        ("credits per million tokens", Rect.fromLTRB(194.7, 259.2, 374, 274.2)),
      ],
    ),
    (
      800,
      [
        ("Model", Rect.fromLTRB(16, 52, 365.1, 67)),
        ("Reads", Rect.fromLTRB(468.4, 52, 504.7, 67)),
        ("Recent", Rect.fromLTRB(603.5, 52, 644.4, 67)),
        ("Writes", Rect.fromLTRB(746.4, 52, 784, 67)),
        ("DeepSeek V4.1 Flash 1214", Rect.fromLTRB(16, 83, 365.1, 101)),
        ("1.3", Rect.fromLTRB(482.1, 83, 504.7, 101)),
        ("900", Rect.fromLTRB(480.6, 101, 504.7, 116)),
        ("Kimi K3", Rect.fromLTRB(16, 181, 365.1, 199)),
        ("42.0", Rect.fromLTRB(752, 181, 784, 199)),
        ("30,000", Rect.fromLTRB(740.4, 199, 784, 214)),
        ("credits per 1,000 words*", Rect.fromLTRB(507.5, 230, 657.6, 245)),
        ("credits per million tokens", Rect.fromLTRB(381.1, 245, 784, 260)),
      ],
    ),
  ]) {
    testWidgets("at standard text the table stays where it was, "
        "${width.round()} points wide", (tester) async {
      await showPrices(tester, width: width);
      expectPlaces(tester, [
        for (final (text, place) in places) (find.text(text).first, place),
      ]);
    });
  }
}
