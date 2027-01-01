import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show Fonts, LxTheme;
import 'package:lexe_bot/widget/components.dart' show LxLogo;

void main() {
  testWidgets("the wordmark's ghost moves neither its line nor its name", (
    tester,
  ) async {
    // The test font's glyphs are squares: the name is measured in its face.
    final hubot = FontLoader("Hubot Sans")
      ..addFont(rootBundle.load("fonts/Hubot-Sans.ttf"));
    await hubot.load();
    final semantics = tester.ensureSemantics();

    // The row lines the wordmark up with the name alone by their baselines,
    // so a ghost that moved the name's baseline would move its top.
    const name = Key("name");
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: Row(
            crossAxisAlignment: CrossAxisAlignment.baseline,
            textBaseline: TextBaseline.alphabetic,
            children: [
              const LxLogo(),
              Text(
                "lexe.bot",
                key: name,
                style: Fonts.of(Brightness.light).fontLogo,
              ),
            ],
          ),
        ),
      ),
    );
    final logo = tester.getRect(find.byType(LxLogo));
    final alone = tester.getRect(find.byKey(name));
    expect(logo.top, alone.top);
    expect(logo.height, alone.height);

    // The name starts after the ghost's 39.09 of the kit's units and the
    // gap's 12.65, an l of 30 being 0.729 em, less the 0.07 em before the l's
    // ink, at 20 px.
    final ghost = (39.09 + 12.65) * 0.729 / 30 - 0.07;
    expect(
      logo.width - alone.width,
      moreOrLessEquals(ghost * 20, epsilon: 0.01),
    );

    // The ghost is decoration: the wordmark reads as its name alone.
    expect(tester.getSemantics(find.byType(LxLogo)).label, "lexe.bot");
    semantics.dispose();
  });

  testWidgets("a test deployment's wordmark carries its tag", (tester) async {
    final semantics = tester.ensureSemantics();
    for (final (flavor, tag) in [
      ("staging", "Staging"),
      ("dev", "Dev"),
      ("prod", null),
      ("design", null),
    ]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: LxLogo(flavor: flavor)),
        ),
      );
      final logo = find.byType(LxLogo);
      final label = tag == null ? "lexe.bot" : "lexe.bot $tag";
      expect(tester.getSemantics(logo).label, label, reason: flavor);
      final tags = find.descendant(of: logo, matching: find.byType(Text));
      // The name's own text, and the tag's if it has one.
      expect(tags, findsNWidgets(tag == null ? 1 : 2), reason: flavor);
      if (tag != null) expect(find.text(tag), findsOneWidget);
    }
    semantics.dispose();
  });

  testWidgets("the tagged logo fits at double text size", (tester) async {
    for (final (family, file) in [
      ("Hubot Sans", "Hubot-Sans"),
      (Fonts.inter, "InterVariable"),
    ]) {
      final loader = FontLoader(family)
        ..addFont(rootBundle.load("fonts/$file.ttf"));
      await loader.load();
    }
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

    // A 320 px toolbar with three actions, the desktop sidebar, and the
    // signed-out page with its gutters.
    for (final (width, size) in [
      (140.0, Fonts.size500),
      (228.0, Fonts.size500),
      (272.0, Fonts.size700),
    ]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: Center(
              child: SizedBox(
                width: width,
                child: LxLogo(size: size, flavor: "staging"),
              ),
            ),
          ),
        ),
      );
      final logo = find.byType(LxLogo);
      final mark = tester.getRect(logo);
      final tag = tester.getRect(find.text("Staging"));
      expect(tester.getSemantics(logo).label, "lexe.bot Staging");
      expect(tag.right, lessThanOrEqualTo(mark.right));
      expect(tag.left, greaterThan(mark.center.dx));
      expect(tag.center.dy, closeTo(mark.center.dy, mark.height * 0.2));
      expect(tag.height / mark.height, closeTo(0.6, 0.06));
    }
  });
}
