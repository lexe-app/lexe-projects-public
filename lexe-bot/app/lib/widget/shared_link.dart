import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ReadySessionView, SessionView, ShareView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/widget/components.dart'
    show Description, copyText, smallButton;
import 'package:lexe_bot/widget/notices.dart' show noticeSender;

/// Until the first sync finishes, a missing record says nothing.
List<ShareView>? sharedLinks(SessionView? session) => switch (session) {
  ReadySessionView(:final account) when !account.sync_.firstSync =>
    account.shares,
  _ => null,
};

/// A shared copy in Files, chat or Settings.
class CopyLink extends StatelessWidget {
  const CopyLink(this.share, {super.key});

  final ShareView share;

  Future<void> copy(BuildContext context) async {
    try {
      await copyText(context, this.share.link, what: "Link");
    } catch (_) {
      // A platform error can contain the link.
      if (!context.mounted) return;
      noticeSender(context)(
        const SnackBar(content: Text("Couldn't copy the link.")),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    if (this.share.stopping) {
      final notice = this.share.stopNotice;
      return Semantics(
        liveRegion: true,
        child: Description(notice == null ? "Stopping…" : "Stopping… $notice"),
      );
    }
    return OutlinedButton(
      onPressed: () => this.copy(context),
      style: smallButton,
      child: const Text("Copy link"),
    );
  }
}
