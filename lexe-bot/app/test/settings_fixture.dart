import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/route/verification.dart' show VerificationPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/components.dart' show openPage;
import 'package:lexe_bot/widget/panes.dart' show panesWidth;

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
  List<rs.SettingsAttention> attention = const [],
  rs.AboutView about = aboutNothing,
}) => rs.SettingsUpdate(
  settings: rs.SettingsView(
    modelFixed: false,
    mode: rs.ApprovalMode.ask,
    send: sendAsk,
    memory: true,
    about: about,
    deposit: const rs.CheckingDepositView(),
    earlierDeposits: const [],
    verification: unverified,
    version: "lexe.bot 0.1.2",
    overview: rs.SettingsOverview(
      cards: cards,
      attention: attention,
      blockedNotifications: const rs.SettingsAttention(
        label: "Allow notifications",
        target: rs.NotificationsSettingsAttentionTarget(),
      ),
    ),
  ),
);

/// Mounts the retained page in its original shell to test its sections.
Future<void> openLegacySettings(
  BuildContext context,
  ClientStore store, {
  required ValueChanged<String?> onChat,
  String? homeOf,
  String? memoryOf,
  bool about = false,
  bool verification = false,
}) => openPage(
  context,
  (inDialog) => SettingsPage(
    store: store,
    onChat: onChat,
    inDialog: inDialog,
    homeOf: homeOf,
    memoryOf: memoryOf,
    about: about,
    verification: verification,
  ),
  width: (window) => window >= panesWidth + 80 ? panesWidth : 620,
);

/// Mounts the retained Verification route in the shell that used it.
Future<void> openLegacyVerification(BuildContext context, ClientStore store) =>
    MediaQuery.sizeOf(context).width >= panesWidth + 80
    ? openLegacySettings(
        context,
        store,
        onChat: store.openChat,
        verification: true,
      )
    : openPage(
        context,
        (inDialog) => VerificationPage(store: store, inDialog: inDialog),
      );
