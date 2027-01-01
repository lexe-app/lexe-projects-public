import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsButton, openSettings;
import 'package:lexe_bot/send_key.dart' show SendKey, SendKeyScope, SendWith;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'fake.dart' show untilShown;
import 'fixtures.dart' show aboutNothing, sendAsk, unverified;

/// A signed-in Settings snapshot for tests of the native page.
rs.SettingsUpdate overviewSettings({
  List<rs.SettingsCard> cards = const [
    rs.SettingsCard(
      kind: rs.SettingsCardKind.agent,
      title: "Agent",
      rows: [
        rs.SettingsRow(
          item: rs.BotsAndRoutinesSettingsItem(),
          label: "Routines",
        ),
      ],
    ),
    rs.SettingsCard(
      kind: rs.SettingsCardKind.you,
      title: "You",
      rows: [
        rs.SettingsRow(item: rs.NameSettingsItem(), label: "Name"),
        rs.SettingsRow(item: rs.TimeZoneSettingsItem(), label: "Time zone"),
      ],
    ),
    rs.SettingsCard(
      kind: rs.SettingsCardKind.account,
      title: "Account",
      rows: [
        rs.SettingsRow(item: rs.LockSettingsItem(), label: "Lock"),
        rs.SettingsRow(
          item: rs.DeleteAccountSettingsItem(),
          label: "Delete account",
        ),
      ],
    ),
    rs.SettingsCard(
      kind: rs.SettingsCardKind.thisDevice,
      title: "This device",
      rows: [
        rs.SettingsRow(
          item: rs.ShareFeedbackSettingsItem(),
          label: "Share feedback",
        ),
      ],
    ),
  ],
  List<rs.SettingsRow>? rows,
  List<rs.SettingsAttention> attention = const [],
  rs.AboutView about = aboutNothing,
  rs.PrivacyView? privacy,
  rs.VerificationView verification = unverified,
}) => rs.SettingsUpdate(
  settings: rs.SettingsView(
    modelFixed: false,
    mode: rs.ApprovalMode.ask,
    send: sendAsk,
    memory: true,
    about: about,
    privacy: privacy,
    deposit: const rs.CheckingDepositView(),
    earlierDeposits: const [],
    verification: verification,
    version: "lexe.bot 0.1.2",
    overview: rs.SettingsOverview(
      cards: rows == null
          ? cards
          : [
              rs.SettingsCard(
                kind: rs.SettingsCardKind.account,
                title: "Account",
                rows: rows,
              ),
            ],
      attention: attention,
      blockedNotifications: const rs.SettingsAttention(
        label: "Allow notifications",
        target: rs.NotificationsSettingsAttentionTarget(),
      ),
    ),
  ),
);

/// Supplies the rows a synthetic settings snapshot exposes.
rs.SettingsView withSettingsRows(
  rs.SettingsView settings,
  List<rs.SettingsRow> rows,
) => rs.SettingsView(
  model: settings.model,
  modelFixed: settings.modelFixed,
  newChatModel: settings.newChatModel,
  effort: settings.effort,
  effortFixed: settings.effortFixed,
  newChatEffort: settings.newChatEffort,
  mode: settings.mode,
  send: settings.send,
  memory: settings.memory,
  loading: settings.loading,
  pending: settings.pending,
  about: settings.about,
  deposit: settings.deposit,
  earlierDeposits: settings.earlierDeposits,
  verification: settings.verification,
  version: settings.version,
  privacy: settings.privacy,
  overview: overviewSettings(rows: rows).settings!.overview,
);

final settingsEntry = find.byType(SettingsButton);
final back = find.widgetWithText(TextButton, "Settings");

Finder _rows(String text) =>
    find.ancestor(of: find.text(text), matching: find.byType(InkWell));

Finder row(String text) => _rows(text).first;

Future<void> press(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

/// Mounts the Settings button with an optional custom entry action.
Future<void> showSettings(
  WidgetTester tester,
  ClientStore store, {
  Size? size,
  double scale = 1,
  ThemeData? theme,
  Widget Function(Widget)? wrap,
  Future<void> Function(BuildContext)? open,
}) async {
  if (size != null) {
    tester.view.physicalSize = size * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
  }
  final app = AppearanceScope(
    appearance: Appearance(
      theme?.brightness == Brightness.dark ? ThemeMode.dark : ThemeMode.light,
    ),
    child: SendKeyScope(
      sendKey: SendKey(SendWith.enter),
      child: MaterialApp(
        key: UniqueKey(),
        theme: theme ?? LxTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(
            context,
          ).copyWith(textScaler: TextScaler.linear(scale)),
          child: child!,
        ),
        home: Scaffold(
          body: Builder(
            builder: (context) => SettingsButton(
              store: store,
              onPressed: () => unawaited(
                open == null
                    ? openSettings(context, store, onChat: (_) {})
                    : open(context),
              ),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpWidget(wrap?.call(app) ?? app);
}

/// Waits for navigation even when the new page has an active spinner.
Future<void> waitForSettingsRoute(WidgetTester tester) async {
  final clock = tester.binding.clock;
  final deadline = clock.fromNowBy(const Duration(seconds: 10));
  while (clock.now().isBefore(deadline)) {
    if (find.byType(Scaffold).evaluate().any((element) {
      final route = ModalRoute.of(element);
      return route != null &&
          route.isCurrent &&
          (route.animation?.isCompleted ?? true);
    })) {
      return;
    }
    await tester.pump(const Duration(milliseconds: 16));
  }
  fail("The Settings route did not finish opening.");
}

Future<void> openSettingsRow(WidgetTester tester, String label) async {
  final matches = _rows(label);
  await untilShown(tester, matches);
  final target = matches.first;
  await tester.ensureVisible(target);
  await tester.tap(target);
  await tester.pump();
  await waitForSettingsRoute(tester);
}

Future<void> openSettingsForTest(
  WidgetTester tester,
  ClientStore store, {
  String? setting,
  Size? size,
  ThemeData? theme,
  Widget Function(Widget)? wrap,
  Future<void> Function(BuildContext)? open,
}) async {
  await showSettings(
    tester,
    store,
    size: size,
    theme: theme,
    wrap: wrap,
    open: open,
  );
  await tester.tap(settingsEntry);
  await tester.pump();
  await waitForSettingsRoute(tester);
  if (setting != null) await openSettingsRow(tester, setting);
}
