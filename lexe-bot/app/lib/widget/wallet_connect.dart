// Connecting a wallet: a button for each wallet, and a pasted string's form
// for a wallet that makes one; or a flow under way in their place. The
// web's `credits/WalletConnect.svelte` and `credits/ConnectFlow.svelte`.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ConnectHow, LexeConnectHow, NwcConnectHow, NwcWallet;
import 'package:flutter/material.dart';
import 'package:lexe_bot/credits.dart'
    show
        AgainFlow,
        AgainPaste,
        BusyFlow,
        EndedFlow,
        FlowPanel,
        OpenFlow,
        WithheldFlow,
        expiryLine,
        nwcName,
        offeredWallets,
        pasteHint;
import 'package:lexe_bot/style.dart' show Fonts, FontsOf, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart' show Balanced;
import 'package:lexe_bot/widget/markdown.dart' show openLink;
import 'package:lexe_bot/widget/payment.dart'
    show BusyLine, Buttons, Checks, Countdown, CreditButton, Look;
import 'package:lexe_bot/widget/qr.dart' show QrCode;

/// Connecting a wallet: Lexe, then the NWC wallets the app offers, which
/// either approve a link in their app or make a connection string to paste;
/// or the flow under way, `panel`, in their place. What it starts, sends
/// and ends goes to the caller.
class WalletConnect extends StatefulWidget {
  const WalletConnect({
    super.key,
    required this.panel,
    this.lead,
    this.hint,
    required this.onConnect,
    required this.onPaste,
    required this.onDismiss,
  });

  /// The flow under way, if any.
  final FlowPanel? panel;

  /// What shows above the wallets.
  final String? lead;

  /// A line under the wallets.
  final String? hint;

  /// Starts a wallet's flow.
  final ValueChanged<ConnectHow> onConnect;

  /// Sends the string pasted for `wallet`, which it then forgets.
  final void Function(String uri, NwcWallet wallet) onPaste;

  /// Ends the flow shown.
  final VoidCallback onDismiss;

  @override
  State<WalletConnect> createState() => _WalletConnectState();
}

class _WalletConnectState extends State<WalletConnect> {
  /// The wallet whose field for a connection string shows, if any.
  NwcWallet? pasting;

  /// The wallet of the string sent last, whose field "Try again" shows.
  NwcWallet? pasted;

  void connect(ConnectHow how) {
    this.setState(() => this.pasting = null);
    this.widget.onConnect(how);
  }

  /// Runs `wallet` as the picker does: its flow, or its field.
  void pick(NwcWallet wallet) {
    if (pasteHint(wallet) == null) {
      return this.connect(NwcConnectHow(wallet: wallet));
    }
    this.setState(() => this.pasting = this.pasting == wallet ? null : wallet);
  }

  void paste(String uri, NwcWallet wallet) {
    this.setState(() {
      this.pasting = null;
      this.pasted = wallet;
    });
    this.widget.onPaste(uri, wallet);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final panel = this.widget.panel;
    if (panel != null) {
      return ConnectFlow(
        panel: panel,
        onAgain: switch (panel) {
          EndedFlow(again: AgainFlow(:final how)) => () => this.connect(how),
          EndedFlow(again: AgainPaste()) => () {
            this.setState(
              () => this.pasting = this.pasted ?? offeredWallets.last,
            );
            this.widget.onDismiss();
          },
          _ => null,
        },
        onDismiss: this.widget.onDismiss,
      );
    }
    final pasting = this.pasting;
    final small = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s300,
      children: [
        if (this.widget.lead case final lead?)
          Center(
            child: Balanced(
              child: Text(lead, textAlign: TextAlign.center, style: small),
            ),
          ),
        Center(
          child: Balanced(
            child: Buttons(
              alignment: WrapAlignment.center,
              children: [
                CreditButton(
                  label: "Lexe",
                  onPressed: () => this.connect(const LexeConnectHow()),
                ),
                for (final wallet in offeredWallets)
                  // A wallet whose field shows says it is open.
                  MergeSemantics(
                    child: Semantics(
                      expanded: pasteHint(wallet) == null
                          ? null
                          : wallet == pasting,
                      child: CreditButton(
                        label: nwcName(wallet),
                        onPressed: () => this.pick(wallet),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
        if (pasting != null)
          _Paste(
            // A field of its own for each wallet, so nothing typed for one
            // carries to the next.
            key: ValueKey(pasting),
            wallet: pasting,
            onPaste: this.paste,
          ),
        if (this.widget.hint case final hint?) Text(hint, style: small),
      ],
    );
  }
}

/// A connection string pasted from `wallet`, a spending credential: hidden
/// as it is typed, never suggested or filled in, and sent on, never kept.
class _Paste extends StatefulWidget {
  const _Paste({super.key, required this.wallet, required this.onPaste});

  final NwcWallet wallet;
  final void Function(String uri, NwcWallet wallet) onPaste;

  @override
  State<_Paste> createState() => _PasteState();
}

class _PasteState extends State<_Paste> {
  final TextEditingController uri = TextEditingController();

  @override
  void dispose() {
    this.uri
      ..clear()
      ..dispose();
    super.dispose();
  }

  /// Sends the string, emptying the field before anything else can read it.
  void connect() {
    final uri = this.uri.text.trim();
    this.uri.clear();
    if (uri.isEmpty) return;
    this.widget.onPaste(uri, this.widget.wallet);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final small = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Space.s300,
      children: [
        if (pasteHint(this.widget.wallet) case final hint?)
          Text(hint, style: small),
        TextField(
          controller: this.uri,
          autofocus: true,
          obscureText: true,
          autocorrect: false,
          enableSuggestions: false,
          enableIMEPersonalizedLearning: false,
          autofillHints: null,
          keyboardType: TextInputType.visiblePassword,
          textInputAction: TextInputAction.done,
          onSubmitted: (_) => this.connect(),
          decoration: const InputDecoration(
            labelText: "Connection string",
            hintText: "nostr+walletconnect://…",
            helperText:
                "A connection string lets lexe.bot spend from the wallet. The "
                "string goes to lexe.bot and is not kept on this device.",
            helperMaxLines: 4,
          ),
        ),
        ListenableBuilder(
          listenable: this.uri,
          builder: (context, _) => CreditButton(
            label: "Connect",
            onPressed: this.uri.text.trim().isEmpty ? null : this.connect,
            look: Look.primary,
          ),
        ),
      ],
    );
  }
}

/// A flow that connects a wallet, in the options' place, as it goes: under
/// way, waiting for the user's approval, or ended without a wallet, which
/// `onAgain` tries again, if it can. "Cancel" and "Close" end it by
/// `onDismiss`.
class ConnectFlow extends StatelessWidget {
  const ConnectFlow({
    super.key,
    required this.panel,
    required this.onAgain,
    required this.onDismiss,
  });

  final FlowPanel panel;
  final VoidCallback? onAgain;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final text = context.fonts.fontUI.copyWith(
      color: p.foreground,
      height: 1.4,
    );
    final label = text.copyWith(fontVariations: [context.fonts.weightMedium]);
    final hint = text.copyWith(color: p.fgSecondary, fontSize: Fonts.size200);
    final cancel = Buttons(
      children: [
        CreditButton(
          label: "Cancel",
          onPressed: this.onDismiss,
          look: Look.ghost,
        ),
      ],
    );
    return Semantics(
      liveRegion: true,
      child: switch (this.panel) {
        BusyFlow(:final line) => Align(
          alignment: Alignment.centerLeft,
          child: BusyLine(line),
        ),
        // Centered: what it asks and when it expires; its link to scan, or
        // a button that follows it; then under a rule what approving lets
        // lexe.bot do; and "Cancel".
        final OpenFlow flow => Column(
          spacing: Space.s300,
          children: [
            Column(
              spacing: Space.s100,
              children: [
                Balanced(
                  child: Text(
                    flow.ask,
                    textAlign: TextAlign.center,
                    style: label,
                  ),
                ),
                // Its own node, apart from the flow's, so that a screen
                // reader isn't told each time it counts down.
                Semantics(
                  container: true,
                  child: Countdown(
                    builder: (now) => Text(
                      expiryLine(flow, now: now),
                      textAlign: TextAlign.center,
                      style: hint,
                    ),
                  ),
                ),
              ],
            ),
            if (!flow.page) ...[
              QrCode(data: flow.link),
              Text("or", style: hint),
            ],
            CreditButton(
              label: flow.open,
              onPressed: () => unawaited(openLink(flow.link)),
              look: Look.primary,
            ),
            Container(
              width: double.infinity,
              margin: const EdgeInsets.only(top: Space.s200),
              padding: const EdgeInsets.only(
                top: Space.s400,
                bottom: Space.s200,
              ),
              decoration: BoxDecoration(
                border: Border(top: BorderSide(color: p.border)),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: Space.s200,
                children: [
                  Text("Once you approve…", style: label),
                  Checks(lines: flow.grants, spacing: Space.s200),
                ],
              ),
            ),
            Align(alignment: Alignment.centerLeft, child: cancel),
          ],
        ),
        WithheldFlow(:final line) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s200,
          children: [
            Text(line, style: text),
            cancel,
          ],
        ),
        // Its words, then its buttons, as far apart as the words are from
        // what is over them.
        EndedFlow(:final lines) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s200,
          children: [
            for (final line in lines) Text(line, style: text),
            Padding(
              padding: const EdgeInsets.only(top: Space.s400),
              child: Buttons(
                children: [
                  if (this.onAgain case final again?)
                    CreditButton(
                      label: "Try again",
                      onPressed: again,
                      small: true,
                    ),
                  CreditButton(
                    label: "Close",
                    onPressed: this.onDismiss,
                    look: Look.ghost,
                    small: true,
                  ),
                ],
              ),
            ),
          ],
        ),
      },
    );
  }
}
