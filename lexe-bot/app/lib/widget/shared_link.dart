import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ReadySessionView, SessionView, ShareView, StopShareIntent;
import 'package:flutter/material.dart';
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Space;
import 'package:lexe_bot/widget/components.dart'
    show Description, confirmForGood, copyText, openPage, smallButton;
import 'package:lexe_bot/widget/notices.dart' show noticeSender;

const _snapshotHint = "Open a message’s menu and choose Share snapshot.";

/// Until the first sync finishes, a missing record says nothing.
List<ShareView>? sharedLinks(SessionView? session) => switch (session) {
  ReadySessionView(:final account) when !account.sync_.firstSync =>
    account.shares,
  _ => null,
};

Future<void> openChatLinks(
  BuildContext context,
  ClientStore store,
  String chat,
) => openPage(
  context,
  (_) => Builder(
    builder: (context) => Scaffold(
      appBar: AppBar(
        title: const Text("Shared links"),
        automaticallyImplyLeading: false,
      ),
      body: ValueListenableBuilder(
        valueListenable: store.session,
        builder: (context, session, _) => ListView(
          padding: const EdgeInsets.all(Space.s400),
          children: [
            SharedLinksList(
              store: store,
              shares: (sharedLinks(session) ?? const [])
                  .where((share) => share.snapshotChat == chat)
                  .toList(),
              inChat: true,
            ),
          ],
        ),
      ),
      bottomNavigationBar: SafeArea(
        minimum: const EdgeInsets.all(Space.s400),
        child: Align(
          alignment: Alignment.centerRight,
          heightFactor: 1,
          child: TextButton(
            autofocus: true,
            onPressed: () => Navigator.of(context).pop(),
            child: const Text("Done"),
          ),
        ),
      ),
    ),
  ),
);

/// Existing copies and their controls, in the account or filtered to a chat.
class SharedLinksList extends StatelessWidget {
  const SharedLinksList({
    super.key,
    required this.store,
    required this.shares,
    this.inChat = false,
  });

  final ClientStore store;
  final List<ShareView> shares;

  /// Hides the source name when every copy is from this chat.
  final bool inChat;

  Future<void> stop(BuildContext context, ShareView share) async {
    final effect = share.stopNotice ?? "The link will stop working.";
    final confirmed = await confirmForGood(
      context,
      scrollable: true,
      title: share.snapshotChat == null
          ? "Stop sharing ${share.fileName}?"
          : "Stop sharing this snapshot?",
      body: "$effect Anyone who already saved a copy keeps it.",
      action: "Stop sharing",
    );
    if (!confirmed || !context.mounted) return;
    this.store.dispatch(
      StopShareIntent(id: share.id, revision: share.revision),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([this.store.homes, this.store.chats]),
    builder: (context, _) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Space.s400,
      children: [
        if (this.shares.isEmpty)
          Description(
            this.inChat || this.store.homes.value.any((h) => h.sharesSnapshots)
                ? _snapshotHint
                : "In Files, open a file’s menu and choose Share.",
          ),
        for (final share in this.shares) this.row(context, share),
      ],
    ),
  );

  Widget row(BuildContext context, ShareView share) {
    final chat = share.snapshotChat;
    final source = chat == null
        ? this.store.home(share.home)?.name ?? "Home unavailable"
        : this.store.chats.value
                  .where((row) => row.id == chat)
                  .firstOrNull
                  ?.title ??
              "Chat unavailable";
    final when = date_format.formatDayAndTime(share.publishedAt);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Space.s100,
      children: [
        Text(chat == null ? share.fileName : "Chat snapshot"),
        Description(this.inChat ? when : "$source · $when"),
        Wrap(
          spacing: Space.s200,
          children: [
            CopyLink(share),
            if (!share.stopping)
              OutlinedButton(
                onPressed: () => this.stop(context, share),
                style: smallButton,
                child: const Text("Stop sharing"),
              ),
          ],
        ),
      ],
    );
  }
}

/// A shared copy in Files, chat or Settings.
class CopyLink extends StatelessWidget {
  const CopyLink(this.share, {super.key, this.autofocus = false});

  final ShareView share;

  /// Gives Copy link the initial focus when its page opens.
  final bool autofocus;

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
      autofocus: this.autofocus,
      onPressed: () => this.copy(context),
      style: smallButton,
      child: const Text("Copy link"),
    );
  }
}
