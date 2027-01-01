// The uploads and downloads of homes' files, as the Files page lists them.

import 'dart:async' show unawaited;

import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/transfers.dart'
    show
        AskingTransfer,
        CancellingTransfer,
        Download,
        FailedTransfer,
        MovingTransfer,
        SavedTransfer,
        Transfer,
        Transfers,
        Upload,
        WaitingTransfer;
import 'package:lexe_bot/widget/blocks.dart' show formatBytes;
import 'package:lexe_bot/widget/components.dart' show smallOutlined;
import 'package:url_launcher/url_launcher.dart' show launchUrl;

/// The uploads and downloads under way, waiting, failed or saved: each
/// one's progress and a cancel, an upload's question whether to replace a
/// file of its name, why one failed, or a saved download's Open.
class TransferList extends StatelessWidget {
  const TransferList({super.key, required this.transfers});

  final Transfers transfers;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: this.transfers,
    builder: (context, _) {
      final all = this.transfers.all;
      if (all.isEmpty) return const SizedBox.shrink();
      final p = LxPalette.of(context);
      return Semantics(
        label: "Transfers",
        container: true,
        child: Container(
          decoration: BoxDecoration(
            color: p.surface,
            borderRadius: BorderRadius.circular(LxRadius.r300),
            border: Border.all(color: p.border),
          ),
          child: Column(
            children: [
              for (final (i, transfer) in all.indexed) ...[
                if (i > 0) Divider(height: 1, color: p.border),
                _TransferRow(
                  key: ValueKey(transfer.id),
                  transfer: transfer,
                  transfers: this.transfers,
                ),
              ],
            ],
          ),
        ),
      );
    },
  );
}

class _TransferRow extends StatelessWidget {
  const _TransferRow({
    super.key,
    required this.transfer,
    required this.transfers,
  });

  final Transfer transfer;
  final Transfers transfers;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final transfer = this.transfer;
    final name = transfer.name;
    final id = transfer.id;
    final small = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      fontFeatures: [Fonts.featTabularNumbers],
    );
    final verb = transfer is Upload ? "Uploading" : "Downloading";

    Widget button(String label, VoidCallback onPressed, {bool main = false}) =>
        main
        ? OutlinedButton(
            onPressed: onPressed,
            style: smallOutlined(context),
            child: Text(label),
          )
        : TextButton(onPressed: onPressed, child: Text(label));
    final cancel = button("Cancel", () => this.transfers.cancel(id));
    final dismiss = button("Dismiss", () => this.transfers.cancel(id));

    final (Widget detail, List<Widget> buttons) = switch (transfer.state) {
      AskingTransfer() => (
        Text("Replace $name?", style: small),
        [
          button(
            "Replace",
            () => this.transfers.answer(id, replace: true),
            main: true,
          ),
          button("Skip", () => this.transfers.answer(id, replace: false)),
        ],
      ),
      FailedTransfer(:final why) => (
        Semantics(
          liveRegion: true,
          child: Text(why, style: small.copyWith(color: p.error)),
        ),
        [dismiss],
      ),
      WaitingTransfer() => (Text("Waiting", style: small), [cancel]),
      SavedTransfer() => (
        Text("Saved", style: small),
        [
          if (transfer case Download(:final to))
            button(
              "Open",
              () => unawaited(launchUrl(Uri.file(to))),
              main: true,
            ),
          dismiss,
        ],
      ),
      MovingTransfer() || CancellingTransfer() => (
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const SizedBox(height: Space.s100),
            LinearProgressIndicator(
              value: transfer.done / (transfer.size == 0 ? 1 : transfer.size),
              minHeight: 3,
              borderRadius: BorderRadius.circular(2),
              color: p.foreground,
              backgroundColor: p.border,
              semanticsLabel: "$verb $name",
            ),
            const SizedBox(height: Space.s100),
            Text(
              transfer.state is CancellingTransfer
                  ? "Cancelling"
                  : "${formatBytes(transfer.done)} of "
                        "${formatBytes(transfer.size)}",
              style: small,
            ),
          ],
        ),
        [if (transfer.state is MovingTransfer) cancel],
      ),
    };

    return Padding(
      padding: const EdgeInsets.fromLTRB(
        Space.s400,
        Space.s200,
        Space.s200,
        Space.s200,
      ),
      child: Row(
        children: [
          Icon(
            transfer is Upload ? LxIcons.upload : LxIcons.download,
            size: 18,
            color: p.fgSecondary,
          ),
          const SizedBox(width: Space.s300),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: context.fonts.fontUI.copyWith(color: p.foreground),
                ),
                detail,
              ],
            ),
          ),
          const SizedBox(width: Space.s200),
          ...buttons,
        ],
      ),
    );
  }
}
