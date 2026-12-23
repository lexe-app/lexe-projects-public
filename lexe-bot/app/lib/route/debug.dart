// Replay the opening on the current account from Settings.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show HomeKind, ShowOpeningIntent, WaitingNewChatView, WhyOut;
import 'package:flutter/material.dart';
import 'package:lexe_bot/credits.dart' show needsPlan, standing;
import 'package:lexe_bot/date_format.dart' show formatTimeOfDay;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show ScrollableSinglePageBody, WarningCallout, openPage;
import 'package:lexe_bot/widget/homes.dart' show haltOf;
import 'package:lexe_bot/widget/sync.dart' show inFirstSync;

/// Five taps on the version in Settings open Debug.
Future<void> openDebug(
  BuildContext context,
  ClientStore store, {
  required VoidCallback onNewChat,
}) => openPage(
  context,
  (inDialog) =>
      DebugPage(store: store, onNewChat: onNewChat, inDialog: inDialog),
);

class DebugPage extends StatelessWidget {
  const DebugPage({
    super.key,
    required this.store,
    required this.onNewChat,
    this.inDialog = false,
  });

  final ClientStore store;
  final VoidCallback onNewChat;

  final bool inDialog;

  /// Don't leave a replay pending behind the plan or a home notice.
  String? get blocked {
    final home = this.store.selectedHome;
    final credits = this.store.readCredit;
    if (haltOf(home) case final halt?) return halt.title;
    if (needsPlan(standing(credits))) {
      return credits?.whyOutMessage ?? "You need a plan to start a chat.";
    }
    if (home == null ||
        credits == null ||
        home.newChat is WaitingNewChatView ||
        inFirstSync(this.store.session.value)) {
      return "Waiting for your account…";
    }

    // Cloud's spent computer doesn't stop a chat on another home.
    if (!credits.outOfCredit) return null;
    final limited = switch (credits.whyOut) {
      WhyOut.daySpent || WhyOut.door || WhyOut.signIn => true,
      WhyOut.belowZero => credits.free != null,
      WhyOut.computerSpent => home.kind == HomeKind.cloud,
      _ => false,
    };
    if (!limited) return null;

    final lead = credits.free?.lead;
    if (lead == null) return credits.whyOutMessage;
    final at = lead.at;
    if (at == null) return lead.before + lead.after;
    final local = DateTime.fromMillisecondsSinceEpoch(at);
    final time = formatTimeOfDay(local.hour, local.minute);
    return "${lead.before}$time${lead.after}";
  }

  /// Shows the opening on a new chat, in a free account's words if `free`.
  void showOpening(BuildContext context, {required bool free}) {
    if (this.blocked != null) return;
    this.store.dispatch(ShowOpeningIntent(free: free));
    Navigator.of(context).pop();
    this.onNewChat();
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Scaffold(
      backgroundColor: this.inDialog ? p.surface : p.background,
      appBar: AppBar(
        backgroundColor: this.inDialog ? p.surface : p.background,
        title: const Text("Debug"),
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: "Close",
          onPressed: () => Navigator.of(context).pop(),
          icon: Icon(this.inDialog ? LxIcons.close : LxIcons.back),
        ),
      ),
      body: ListenableBuilder(
        listenable: Listenable.merge([
          this.store.session,
          this.store.homes,
          this.store.credits,
        ]),
        builder: (context, _) {
          final reason = this.blocked;
          return ScrollableSinglePageBody(
            useFullWidth: this.inDialog,
            padding: EdgeInsets.only(
              bottom: MediaQuery.paddingOf(context).bottom,
            ),
            body: [
              const Padding(
                padding: EdgeInsets.all(Space.s400),
                child: Text(
                  "This uses your real account and connections. If you've "
                  "already had a chat, connecting mail here won't start an "
                  "inbox review.",
                ),
              ),
              if (reason != null)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: Space.s400),
                  child: WarningCallout(child: Text(reason)),
                ),
              for (final (label, free) in const [
                ("Show the first chat again", false),
                ("Show it as a free account", true),
              ])
                ListTile(
                  title: Text(label),
                  enabled: reason == null,
                  onTap: () => this.showOpening(context, free: free),
                ),
            ],
          );
        },
      ),
    );
  }
}
