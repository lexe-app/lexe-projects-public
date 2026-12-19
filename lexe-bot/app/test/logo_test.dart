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
        home: const Scaffold(
          body: Row(
            crossAxisAlignment: CrossAxisAlignment.baseline,
            textBaseline: TextBaseline.alphabetic,
            children: [
              LxLogo(),
              Text("lexe.bot", key: name, style: Fonts.fontLogo),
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
}
