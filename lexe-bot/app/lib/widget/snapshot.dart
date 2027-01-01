import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show Description, ErrorLine, Spinner, WholeWords, busyButton, openPage;
import 'package:lexe_bot/widget/shared_link.dart' show CopyLink, sharedLinks;

const shareSnapshotLabel = "Share snapshot";

/// Shows the client's review and discards it when the page closes.
Future<void> openSnapshot(
  BuildContext context,
  ClientStore store,
  String id,
) async {
  await openPage(
    context,
    (wide) => ListenableBuilder(
      listenable: Listenable.merge([store.chat, store.session]),
      builder: (context, _) {
        final review = store.chat.value?.snapshot;
        if (review == null || review.id != id) {
          final route = ModalRoute.of(context);
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (context.mounted && route?.isCurrent == true) {
              Navigator.of(context).pop();
            }
          });
          return const SizedBox.shrink();
        }
        if (review.status case rs.SharedSnapshotStatus(:final id)) {
          final share = sharedLinks(
            store.session.value,
          )?.where((copy) => copy.id == id).firstOrNull;
          return _Success(share: share, wide: wide);
        }
        return _Review(review: review, wide: wide, dispatch: store.dispatch);
      },
    ),
    width: (_) => 960,
  );
  if (!store.isClosed) store.dispatch(rs.CloseSnapshotIntent(review: id));
}

class _Review extends StatefulWidget {
  const _Review({
    required this.review,
    required this.wide,
    required this.dispatch,
  });

  final rs.SnapshotReviewView review;
  final bool wide;
  final ValueChanged<rs.Intent> dispatch;

  @override
  State<_Review> createState() => _ReviewState();
}

class _ReviewState extends State<_Review> {
  final GlobalKey error = GlobalKey();
  bool selecting = false;
  bool submitting = false;

  bool get sharing =>
      this.submitting || this.widget.review.status is rs.SharingSnapshotStatus;

  @override
  void didUpdateWidget(_Review oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.review != this.widget.review) this.selecting = false;
    if (oldWidget.review.status != this.widget.review.status) {
      this.submitting = false;
      if (this.widget.review.status is rs.FailedSnapshotStatus) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (this.error.currentContext case final error?) {
            unawaited(Scrollable.ensureVisible(error));
          }
        });
      }
    }
  }

  void select(rs.SnapshotMessageView message, bool included) {
    if (this.sharing || this.selecting) return;
    // Share waits until the document reflects the changed selection.
    this.setState(() => this.selecting = true);
    this.widget.dispatch(
      rs.SelectSnapshotMessageIntent(
        review: this.widget.review.id,
        message: message.id,
        included: included,
      ),
    );
  }

  void share() {
    if (this.sharing || this.selecting) return;
    this.setState(() => this.submitting = true);
    this.widget.dispatch(rs.ShareSnapshotIntent(review: this.widget.review.id));
  }

  Widget actions(BuildContext context) => OverflowBar(
    spacing: Space.s200,
    overflowSpacing: Space.s100,
    overflowAlignment: OverflowBarAlignment.end,
    children: [
      TextButton(
        autofocus: true,
        onPressed: this.sharing
            ? null
            : () {
                if (!this.sharing) Navigator.of(context).pop();
              },
        child: const Text("Cancel"),
      ),
      if (this.sharing)
        FilledButton(
          onPressed: null,
          style: busyButton(context),
          child: const Row(
            mainAxisSize: MainAxisSize.min,
            spacing: Space.s200,
            children: [
              Spinner(),
              Flexible(child: WholeWords("Sharing…")),
            ],
          ),
        )
      else
        FilledButton(
          onPressed: this.selecting ? null : this.share,
          child: const Text("Share"),
        ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final review = this.widget.review;
    final sharing = this.sharing;
    final selected = review.messages.where((row) => row.included).length;
    final messages = [
      const SliverToBoxAdapter(
        child: Padding(
          padding: EdgeInsets.all(Space.s400),
          child: _Heading("Messages"),
        ),
      ),
      SliverList.builder(
        itemCount: review.messages.length,
        itemBuilder: (context, index) {
          final message = review.messages[index];
          final last = selected == 1 && message.included;
          return MergeSemantics(
            child: Semantics(
              hint: last ? "At least one message must stay selected." : null,
              child: CheckboxListTile(
                value: message.included,
                onChanged: sharing || last
                    ? null
                    : (included) => this.select(message, included!),
                controlAffinity: ListTileControlAffinity.leading,
                title: Text(message.speaker),
                subtitle: Text(
                  message.excerpt,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            ),
          );
        },
      ),
    ];
    final preview = SliverToBoxAdapter(
      child: Padding(
        padding: const EdgeInsets.all(Space.s400),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Space.s200,
          children: [
            const _Heading("Markdown preview"),
            ColoredBox(
              color: LxPalette.of(context).surface,
              child: Padding(
                padding: const EdgeInsets.all(Space.s300),
                child: Text(review.text, style: Fonts.fontMono),
              ),
            ),
          ],
        ),
      ),
    );
    final count = Semantics(
      container: true,
      liveRegion: true,
      child: Description("$selected of ${review.messages.length} messages"),
    );
    final disclosure = Padding(
      padding: const EdgeInsets.fromLTRB(Space.s400, Space.s200, Space.s400, 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Space.s200,
        children: [
          if (review.status case rs.FailedSnapshotStatus(:final why))
            Semantics(
              container: true,
              liveRegion: true,
              child: ErrorLine(why, key: this.error),
            ),
          const Description(
            "Anyone with the link can read this copy. "
            "Attachments, files and tool steps are left out.",
          ),
        ],
      ),
    );
    const messagesKey = ValueKey("snapshot messages");

    return PopScope(
      canPop: !sharing,
      child: Scaffold(
        body: SafeArea(
          child: LayoutBuilder(
            builder: (context, room) {
              // At large text sizes, save vertical room for the rows. The
              // count stays mounted to announce changes to the selection.
              final scale =
                  MediaQuery.textScalerOf(context).scale(Fonts.size200) /
                  Fonts.size200;
              final compact = !this.widget.wide && room.maxHeight < 320 * scale;
              return Column(
                children: [
                  if (!compact) _Title(shareSnapshotLabel, detail: count),
                  Expanded(
                    child: this.widget.wide
                        ? Row(
                            children: [
                              Expanded(
                                flex: 2,
                                child: CustomScrollView(
                                  key: messagesKey,
                                  primary: false,
                                  slivers: messages,
                                ),
                              ),
                              const VerticalDivider(width: 1),
                              Expanded(
                                flex: 3,
                                child: CustomScrollView(
                                  primary: false,
                                  slivers: [preview],
                                ),
                              ),
                            ],
                          )
                        : CustomScrollView(
                            key: messagesKey,
                            primary: false,
                            slivers: [
                              if (compact) ...[
                                const SliverToBoxAdapter(
                                  child: _Title(shareSnapshotLabel),
                                ),
                                SliverToBoxAdapter(child: disclosure),
                              ],
                              ...messages,
                              preview,
                            ],
                          ),
                  ),
                  const Divider(),
                  if (!compact)
                    ConstrainedBox(
                      constraints: BoxConstraints(
                        maxHeight: room.maxHeight * 0.4,
                      ),
                      child: SingleChildScrollView(
                        primary: false,
                        child: disclosure,
                      ),
                    ),
                  Padding(
                    padding: const EdgeInsets.all(Space.s400),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      spacing: Space.s100,
                      children: [
                        if (compact) count,
                        Align(
                          alignment: Alignment.centerRight,
                          child: this.actions(context),
                        ),
                      ],
                    ),
                  ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}

class _Heading extends StatelessWidget {
  const _Heading(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Semantics(
    header: true,
    child: Text(this.text, style: Theme.of(context).textTheme.titleSmall),
  );
}

class _Success extends StatelessWidget {
  const _Success({required this.share, required this.wide});

  final rs.ShareView? share;
  final bool wide;

  @override
  Widget build(BuildContext context) {
    final page = Scaffold(
      body: SafeArea(
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              const _Title("Snapshot shared"),
              Padding(
                padding: const EdgeInsets.all(Space.s400),
                child: OverflowBar(
                  alignment: MainAxisAlignment.end,
                  spacing: Space.s200,
                  overflowSpacing: Space.s100,
                  overflowAlignment: OverflowBarAlignment.end,
                  children: [
                    TextButton(
                      onPressed: () => Navigator.of(context).pop(),
                      child: const Text("Done"),
                    ),
                    if (this.share case final share?)
                      CopyLink(share, autofocus: true),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
    if (!this.wide) return page;
    // Leave room under the buttons for the clipboard notice.
    return SizedBox(
      width: 440,
      height: 112 + MediaQuery.textScalerOf(context).scale(84),
      child: page,
    );
  }
}

class _Title extends StatelessWidget {
  const _Title(this.text, {this.detail});

  final String text;
  final Widget? detail;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(Space.s400),
    child: Align(
      alignment: Alignment.centerLeft,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Space.s100,
        children: [
          Semantics(
            header: true,
            child: Text(
              this.text,
              style: Theme.of(context).appBarTheme.titleTextStyle,
            ),
          ),
          ?this.detail,
        ],
      ),
    ),
  );
}
