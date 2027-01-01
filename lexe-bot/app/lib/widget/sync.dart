// How this device's copy of the account's log stands.

import 'dart:math' show max;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ConnectingSyncState,
        OfflineSyncState,
        ReadySessionView,
        RefusedSyncState,
        SessionView,
        SyncView;
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart' show Spinner;

/// The account's sync, while it is ready; none otherwise.
SyncView? syncOf(SessionView? session) => switch (session) {
  ReadySessionView(:final account) => account.sync_,
  _ => null,
};

/// Whether the device is in its first sync, which lists only the chats made
/// here until it ends.
bool inFirstSync(SessionView? session) => syncOf(session)?.firstSync ?? false;

/// Whether lexe.bot erases what is deleted, as a chat, as the log last said:
/// not until the account is open and its log read.
bool erasesDeleted(SessionView? session) => switch (session) {
  ReadySessionView(:final account) => account.erases,
  _ => false,
};

/// Whether lexe.bot also erases the notes of a memory that is cleared, as the
/// log last said: not until the account is open and its log read.
bool erasesEntries(SessionView? session) => switch (session) {
  ReadySessionView(:final account) => account.erasesEntries,
  _ => false,
};

/// A quiet word while the device connects; nothing otherwise. While it is
/// offline, [SyncOfflineLine] says why.
class SyncNote extends StatelessWidget {
  const SyncNote({super.key, required this.session});

  final ValueListenable<SessionView?> session;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: this.session,
    builder: (context, session, _) {
      if (syncOf(session)?.state is! ConnectingSyncState) {
        return const SizedBox.shrink();
      }
      return Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          const Spinner(size: 11),
          const SizedBox(width: Space.s100),
          Text(
            "Connecting",
            style: context.fonts.fontUI.copyWith(
              color: LxPalette.of(context).fgSecondary,
              fontSize: Fonts.size100,
            ),
          ),
        ],
      );
    },
  );
}

/// While the device is offline, "Offline, retrying", and under it why, in
/// the core's words: cut to fit, and whole in its tooltip and once tapped,
/// as a phone has no pointer to hover with. A refused log has its own
/// banner, [SyncRefusedBanner].
class SyncOfflineLine extends StatefulWidget {
  const SyncOfflineLine({super.key, required this.session});

  final ValueListenable<SessionView?> session;

  @override
  State<SyncOfflineLine> createState() => _SyncOfflineLineState();
}

class _SyncOfflineLineState extends State<SyncOfflineLine> {
  /// Tapped, so the words show whole.
  bool whole = false;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return ValueListenableBuilder(
      valueListenable: this.widget.session,
      builder: (context, session, _) {
        final state = syncOf(session)?.state;
        if (state is! OfflineSyncState) return const SizedBox.shrink();
        final words = state.error.message;
        final style = context.fonts.fontUI.copyWith(
          color: p.fgSecondary,
          fontSize: Fonts.size100,
        );
        return Tooltip(
          message: words,
          // The line reads the words out whole, even when cut.
          excludeFromSemantics: true,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => this.setState(() => this.whole = !this.whole),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: Space.s100),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(top: 1),
                    child: Icon(LxIcons.offline, size: 14, color: p.fgTertiary),
                  ),
                  const SizedBox(width: Space.s100),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text("Offline, retrying", style: style),
                        Text(
                          words,
                          maxLines: this.whole ? null : 1,
                          overflow: this.whole ? null : TextOverflow.ellipsis,
                          style: style,
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

/// The server's log no longer matches this device's copy, so the device
/// stopped syncing: the user must see that, in the core's words, and how to
/// start over, with "Sign out". The web client says the same words.
class SyncRefusedBanner extends StatelessWidget {
  const SyncRefusedBanner({
    super.key,
    required this.session,
    required this.onSignOut,
  });

  final ValueListenable<SessionView?> session;

  /// Asks to sign out, which starts over from the server's copy.
  final VoidCallback onSignOut;

  static const _padding = EdgeInsets.symmetric(
    horizontal: Space.s400,
    vertical: Space.s300,
  );
  static const _border = 1.0;
  static TextStyle _text(BuildContext context) =>
      context.fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.4);

  /// The height of `lines` lines of its words.
  static double _lines(BuildContext context, int lines) {
    final text = _text(context);
    return lines *
        MediaQuery.textScalerOf(context).scale(text.fontSize!) *
        text.height!;
  }

  /// The most that the button takes.
  static double _button(BuildContext context) {
    final style = context.fonts.fontButton;
    return max(
      kMinInteractiveDimension,
      MediaQuery.textScalerOf(context).scale(style.fontSize!) * style.height!,
    );
  }

  /// The height that shows the heading's first line whole, or the button once
  /// scrolled to.
  static double leastHeight(BuildContext context) =>
      max(_padding.top + _lines(context, 1), _button(context)) + _border;

  /// The height from which the button keeps its place, whole, under words
  /// that scroll. With less, the button scrolls with them.
  static double heightWithButton(BuildContext context) =>
      _padding.vertical +
      _lines(context, 2) +
      Space.s200 +
      _button(context) +
      _border;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return ValueListenableBuilder(
      valueListenable: this.session,
      builder: (context, session, _) {
        final state = syncOf(session)?.state;
        if (state is! RefusedSyncState) return const SizedBox.shrink();
        final text = _text(context).copyWith(color: p.foreground);
        final words = Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              "This device stopped syncing",
              style: text.copyWith(
                fontVariations: [context.fonts.weightSemiBold],
              ),
            ),
            const SizedBox(height: Space.s100),
            Text(state.error.message, style: text),
            const SizedBox(height: Space.s100),
            Text(
              "This device keeps its own copy, and sends nothing. To "
              "use the server's copy, sign out and sign in again. "
              "Anything that only this device has is then lost.",
              style: text.copyWith(
                color: p.fgSecondary,
                fontSize: Fonts.size100,
              ),
            ),
          ],
        );
        final signOut = Padding(
          padding: const EdgeInsets.only(top: Space.s200),
          child: OutlinedButton(
            onPressed: this.onSignOut,
            style: OutlinedButton.styleFrom(
              minimumSize: const Size(0, 32),
              visualDensity: VisualDensity.compact,
            ),
            child: const Text("Sign out"),
          ),
        );
        Widget beside(List<Widget> children) => Padding(
          padding: _padding,
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(LxIcons.error, size: 18, color: p.error, fill: 1),
              const SizedBox(width: Space.s200),
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: children,
                ),
              ),
            ],
          ),
        );

        return Container(
          width: double.infinity,
          decoration: BoxDecoration(
            color: p.error.withValues(alpha: 0.08),
            border: Border(
              bottom: BorderSide(color: p.error, width: _border),
            ),
          ),
          child: LayoutBuilder(
            builder: (context, room) =>
                room.maxHeight + _border >= heightWithButton(context)
                ? beside([
                    Flexible(
                      child: SingleChildScrollView(
                        primary: false,
                        child: words,
                      ),
                    ),
                    signOut,
                  ])
                // Two lines end above the button, so its edge never cuts
                // through the button before the user scrolls.
                : ConstrainedBox(
                    constraints: BoxConstraints(
                      maxHeight: _padding.top + _lines(context, 2),
                    ),
                    child: SingleChildScrollView(
                      primary: false,
                      child: beside([words, signOut]),
                    ),
                  ),
          ),
        );
      },
    );
  }
}
