// How heavy text and icons are: lighter on macOS, which thickens them, by the
// theme, and as the numbers say elsewhere.

import 'package:flutter/foundation.dart' show defaultTargetPlatform, listEquals;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/style.dart' show Fonts, FontsOf, LxIcons, LxTheme;
import 'package:lexe_bot/widget/chats.dart'
    show ChatSearchField, ChatTile, SearchHitTile;

import 'fake.dart' show drawUntil, startFake, untilShown;

const _limit = Timeout(Duration(seconds: 60));

/// The `axis` of the font that `text` is drawn with, such as its weight, in
/// an `inside` if given.
double? _axis(
  WidgetTester tester,
  String text, {
  String axis = "wght",
  Type? inside,
}) {
  double? found;
  void visit(InlineSpan span, TextStyle? above) {
    if (span is! TextSpan) return;
    final style = above?.merge(span.style) ?? span.style;
    if (span.text == text) {
      found = style?.fontVariations
          ?.where((variation) => variation.axis == axis)
          .firstOrNull
          ?.value;
    }
    for (final child in span.children ?? const <InlineSpan>[]) {
      visit(child, style);
    }
  }

  for (final paragraph in tester.renderObjectList<RenderParagraph>(
    inside == null
        ? find.byType(RichText)
        : find.descendant(
            of: find.byType(inside),
            matching: find.byType(RichText),
          ),
  )) {
    visit(paragraph.text, null);
  }
  return found;
}

double? _icon(WidgetTester tester, IconData icon, {String axis = "wght"}) =>
    _axis(tester, String.fromCharCode(icon.codePoint), axis: axis);

/// What the new chat's screen and its sidebar draw: the weights of a prompt,
/// the credits left, a chat that isn't open, a heading, an icon and Send's,
/// and the icons' optical size.
List<double?> _drawn(WidgetTester tester) => [
  _axis(tester, "Help me understand my blood test results"),
  _axis(tester, "15,345 credits left"),
  _axis(tester, "Weekly report"),
  _axis(tester, "HOMES"),
  _icon(tester, LxIcons.routines),
  _icon(tester, LxIcons.send),
  _icon(tester, LxIcons.routines, axis: "opsz"),
];

/// Changes the system's theme, and lets the change play out: a button's icon
/// starts on the new theme once the text has reached it.
Future<void> _turn(WidgetTester tester, Brightness brightness) async {
  tester.platformDispatcher.platformBrightnessTestValue = brightness;
  await tester.pump();
  for (var i = 0; i < 4; i++) {
    await tester.pump(kThemeAnimationDuration);
  }
}

/// Shows the app in a desktop's window, in the light theme.
Future<void> _open(WidgetTester tester) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = const Size(1280, 860);
  addTearDown(tester.view.reset);
  addTearDown(tester.platformDispatcher.clearAllTestValues);
  tester.platformDispatcher.platformBrightnessTestValue = Brightness.light;
  await tester.pumpWidget(LexeBotApp(store: startFake("files_linked")));
}

const _plain = [500.0, 600.0, 500.0, 600.0, 500.0, 600.0, 24.0];
const _macLight = [335.0, 418.0, 335.0, 515.0, 350.0, 420.0, 20.0];
const _macDark = [280.0, 356.0, 280.0, 444.0, 300.0, 360.0, 20.0];

void main() {
  testWidgets(
    "the app draws lighter on a Mac alone, and follows the system's theme",
    (tester) async {
      final mac = defaultTargetPlatform == TargetPlatform.macOS;
      await _open(tester);
      await drawUntil(
        tester,
        () => listEquals(_drawn(tester), mac ? _macLight : _plain),
        what: "the new chat's screen",
      );

      await _turn(tester, Brightness.dark);
      expect(_drawn(tester), mac ? _macDark : _plain);

      await _turn(tester, Brightness.light);
      expect(_drawn(tester), mac ? _macLight : _plain);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.macOS,
      TargetPlatform.iOS,
      TargetPlatform.android,
      TargetPlatform.windows,
      TargetPlatform.linux,
    }),
    timeout: _limit,
  );

  testWidgets(
    "only the open chat's title is at medium on a Mac, found or listed",
    (tester) async {
      final mac = defaultTargetPlatform == TargetPlatform.macOS;
      final (closed, open) = mac ? (335, 418) : (500, 500);
      double? listed(String title) => _axis(tester, title, inside: ChatTile);
      double? found(String title) =>
          _axis(tester, title, inside: SearchHitTile);

      await _open(tester);
      await untilShown(tester, find.text("Weekly report"));
      await tester.tap(find.text("Weekly report"));
      await drawUntil(
        tester,
        () => tester
            .widgetList<ChatTile>(find.byType(ChatTile))
            .any((tile) => tile.selected),
        what: "the chat to open",
      );
      expect(listed("Weekly report"), open);
      expect(listed("Three days in Lisbon"), closed);

      final search = find.descendant(
        of: find.byType(ChatSearchField),
        matching: find.byType(TextField),
      );
      for (final (title, weight) in [
        ("Weekly report", open),
        ("Three days in Lisbon", closed),
      ]) {
        await tester.enterText(search, title);
        await untilShown(tester, find.widgetWithText(SearchHitTile, title));
        expect(found(title), weight);
      }
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.macOS,
      TargetPlatform.windows,
    }),
    timeout: _limit,
  );

  testWidgets(
    "the Credits window's chevrons have a weight on a Mac",
    (tester) async {
      final mac = defaultTargetPlatform == TargetPlatform.macOS;
      await _open(tester);
      await untilShown(tester, find.text("Credits"));
      await tester.tap(find.text("Credits"));
      await untilShown(tester, find.text("Model prices"));
      Finder chevron(IconData icon) => find.descendant(
        of: find.widgetWithText(ListTile, "Model prices"),
        matching: find.byIcon(icon),
      );
      final (down, up) = mac
          ? (LxIcons.chevronDown, LxIcons.chevronUp)
          : (Icons.expand_more, Icons.expand_less);
      expect(chevron(down), findsOne);

      await tester.ensureVisible(find.text("Model prices"));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Model prices"));
      await untilShown(tester, chevron(up));
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.macOS,
      TargetPlatform.windows,
    }),
    timeout: _limit,
  );

  testWidgets(
    "Material's own text takes the theme's weights",
    (tester) async {
      final mac = defaultTargetPlatform == TargetPlatform.macOS;
      for (final (theme, normal, medium) in [
        (LxTheme.light(), mac ? 335 : 400, mac ? 418 : 500),
        (LxTheme.dark(), mac ? 280 : 400, mac ? 356 : 500),
      ]) {
        final own = Typography.material2021(
          platform: defaultTargetPlatform,
        ).englishLike;
        final ours = theme.textTheme;
        for (final (mine, material) in [
          (ours.displayLarge, own.displayLarge),
          (ours.displayMedium, own.displayMedium),
          (ours.displaySmall, own.displaySmall),
          (ours.headlineLarge, own.headlineLarge),
          (ours.headlineMedium, own.headlineMedium),
          (ours.headlineSmall, own.headlineSmall),
          (ours.titleLarge, own.titleLarge),
          (ours.titleMedium, own.titleMedium),
          (ours.titleSmall, own.titleSmall),
          (ours.bodyLarge, own.bodyLarge),
          (ours.bodyMedium, own.bodyMedium),
          (ours.bodySmall, own.bodySmall),
          (ours.labelLarge, own.labelLarge),
          (ours.labelMedium, own.labelMedium),
          (ours.labelSmall, own.labelSmall),
        ]) {
          expect(
            mine!.fontWeight!.value,
            material!.fontWeight == FontWeight.w500 ? medium : normal,
          );
        }
      }
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.macOS,
      TargetPlatform.iOS,
    }),
    timeout: _limit,
  );

  testWidgets(
    "a theme inside another has its own weights",
    (tester) async {
      late Fonts outer, inner;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Builder(
            builder: (context) {
              outer = context.fonts;
              return Theme(
                data: LxTheme.dark(),
                child: Builder(
                  builder: (context) {
                    inner = context.fonts;
                    return const SizedBox();
                  },
                ),
              );
            },
          ),
        ),
      );
      expect((outer.weightNormal.value, inner.weightNormal.value), (335, 280));
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    timeout: _limit,
  );
}
