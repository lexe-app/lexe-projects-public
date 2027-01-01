import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp, SessionGate;
import 'package:lexe_bot/route/credits.dart' show CreditsPage, openCredits;
import 'package:lexe_bot/route/files.dart' show FilesPage, openFilesPage;
import 'package:lexe_bot/widget/components.dart' show copyText;

import 'fixtures.dart' show TestStore;

void main() {
  for (final (name, page, open) in [
    ('Credits', CreditsPage, openCredits),
    ('Files', FilesPage, openFilesPage),
  ]) {
    testWidgets('$name shows an app notice once in front', (tester) async {
      tester.view.physicalSize =
          const Size(1280, 800) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final t = TestStore()..signIn();
      await tester.pumpWidget(LexeBotApp(store: t.store));
      final context = tester.element(find.byType(SessionGate));
      unawaited(open(context, t.store));
      await tester.pumpAndSettle();
      final dialog = find.ancestor(
        of: find.byType(page),
        matching: find.byType(Dialog),
      );
      expect(dialog, findsOneWidget);

      const message = 'A request failed.';
      t.apply(
        const rs.ErrorUpdate(
          error: rs.ErrorView(kind: rs.ErrorKind.other, message: message),
        ),
      );
      await tester.pumpAndSettle();

      final bar = find.byType(SnackBar);
      expect(bar, findsOneWidget);
      expect(bar.hitTestable(), findsOneWidget);
      expect(find.descendant(of: dialog, matching: bar), findsOneWidget);
      expect(find.text(message), findsOneWidget);

      Navigator.of(tester.element(dialog)).pop();
      await tester.pumpAndSettle();
      expect(bar, findsNothing);

      t.apply(
        const rs.ErrorUpdate(
          error: rs.ErrorView(kind: rs.ErrorKind.other, message: 'Try again.'),
        ),
      );
      await tester.pumpAndSettle();
      expect(bar, findsOneWidget);
      expect(bar.hitTestable(), findsOneWidget);
      expect(find.text('Try again.'), findsOneWidget);
    });
  }

  testWidgets('a copy from behind shows an app notice once in front', (
    tester,
  ) async {
    tester.view.physicalSize =
        const Size(1280, 800) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (_) async => null,
    );
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    final t = TestStore()..signIn();
    await tester.pumpWidget(LexeBotApp(store: t.store));
    final window = tester.element(find.byType(SessionGate));
    unawaited(openCredits(window, t.store));
    await tester.pumpAndSettle();
    final credits = tester.element(find.byType(CreditsPage));
    unawaited(openFilesPage(credits, t.store));
    await tester.pumpAndSettle();

    // The copy can complete in a page behind the one the user is looking at.
    await copyText(credits, 'Example text');
    await tester.pumpAndSettle();

    final bar = find.byType(SnackBar);
    expect(bar, findsOneWidget);
    expect(bar.hitTestable(), findsOneWidget);
    expect(
      find.descendant(of: find.byType(FilesPage), matching: bar),
      findsOneWidget,
    );
    expect(find.text('Text copied'), findsOneWidget);
  });
}
