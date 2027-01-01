// Replacing the account's recovery code, or making its first: the password,
// then the new code on the page that shows a new account's, which the core
// sends once the user says it is saved. The web says the same words.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ReadySessionView,
        RecoveryChange,
        RefusedRecoveryChange,
        SendingRecoveryChange,
        ShowingRecoveryChange,
        StretchingRecoveryChange;
import 'package:flutter/material.dart';
import 'package:lexe_bot/route/signed_out.dart' show RecoveryCodePage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show FontsOf, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        HeadingText,
        LxFilledButton,
        PasswordField,
        ScrollableSinglePageBody,
        Spinner,
        SubheadingText;

/// Opens the replacement of the account's recovery code, a page of its own
/// as a sign-up's code has.
Future<void> openReplaceRecoveryCode(BuildContext context, ClientStore store) =>
    Navigator.of(context).push(
      MaterialPageRoute(builder: (_) => ReplaceRecoveryCodePage(store: store)),
    );

/// The replacement, as the account's `recovery_change` drives it: the
/// password, then the new code. It closes once lexe.bot takes the code.
/// Leaving drops a code unsent, or a refusal; it can't be left while the
/// core checks the password or sends the code.
class ReplaceRecoveryCodePage extends StatefulWidget {
  const ReplaceRecoveryCodePage({super.key, required this.store});

  final ClientStore store;

  @override
  State<ReplaceRecoveryCodePage> createState() =>
      _ReplaceRecoveryCodePageState();
}

class _ReplaceRecoveryCodePageState extends State<ReplaceRecoveryCodePage> {
  final TextEditingController password = TextEditingController();
  final FocusNode field = FocusNode();

  /// The replacement as last seen, to tell a new refusal, or a send that
  /// ended.
  RecoveryChange? seen;

  @override
  void initState() {
    super.initState();
    this.seen = this.change;
    this.widget.store.session.addListener(this.onSession);
  }

  @override
  void dispose() {
    this.widget.store.session.removeListener(this.onSession);
    this.password.dispose();
    this.field.dispose();
    super.dispose();
  }

  AccountView? get account => switch (this.widget.store.session.value) {
    ReadySessionView(:final account) => account,
    _ => null,
  };

  RecoveryChange? get change => this.account?.recoveryChange;

  /// Focuses the field again on each new refusal, once it is enabled, and
  /// closes once lexe.bot took the code.
  void onSession() {
    final (seen, change) = (this.seen, this.change);
    this.seen = change;
    if (change is RefusedRecoveryChange && change != seen) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (this.mounted) this.field.requestFocus();
      });
    }
    if (seen is SendingRecoveryChange && change == null && this.mounted) {
      Navigator.of(this.context).pop();
    }
  }

  /// Sends the password, emptying the field before anything else can read
  /// it.
  void make() {
    final password = this.password.text;
    if (password.isEmpty) return;
    this.password.clear();
    this.widget.store.dispatch(
      rs.ReplaceRecoveryCodeIntent(password: password),
    );
  }

  void leave() => Navigator.of(this.context).maybePop();

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([this.widget.store.session, this.password]),
    builder: (context, _) {
      final account = this.account;
      // Locked or signed out, which the app's gate shows instead.
      if (account == null) return const SizedBox.shrink();
      final change = account.recoveryChange;
      final working =
          change is StretchingRecoveryChange || change is SendingRecoveryChange;
      return PopScope(
        canPop: !working,
        onPopInvokedWithResult: (didPop, _) {
          final change = this.change;
          if (didPop &&
              (change is ShowingRecoveryChange ||
                  change is RefusedRecoveryChange)) {
            this.widget.store.dispatch(const rs.CancelRecoveryCodeIntent());
          }
        },
        child: switch (change) {
          ShowingRecoveryChange(:final code, :final error, :final maybeTaken) =>
            RecoveryCodePage(
              store: this.widget.store,
              account: account.number,
              code: code,
              email: account.email,
              replacing: (
                sending: false,
                error: error?.message,
                maybeTaken: maybeTaken,
                onCancel: this.leave,
              ),
            ),
          SendingRecoveryChange(:final code) => RecoveryCodePage(
            store: this.widget.store,
            account: account.number,
            code: code,
            email: account.email,
            replacing: (
              sending: true,
              error: null,
              maybeTaken: false,
              onCancel: this.leave,
            ),
          ),
          _ => this.passwordStep(account, change),
        },
      );
    },
  );

  /// The password, which the core checks here before it makes the code.
  Widget passwordStep(AccountView account, RecoveryChange? change) {
    final p = LxPalette.of(this.context);
    final first = account.noRecoveryCode;
    final stretching = change is StretchingRecoveryChange;
    final refused = switch (change) {
      RefusedRecoveryChange(:final error) => error.message,
      _ => null,
    };
    return Scaffold(
      appBar: AppBar(
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: "Back",
          onPressed: stretching ? null : this.leave,
          icon: Icon(LxIcons.back),
        ),
      ),
      body: AutofillGroup(
        child: ScrollableSinglePageBody(
          body: [
            HeadingText(
              text: first
                  ? "Make a recovery code"
                  : "Replace your recovery code",
            ),
            SubheadingText(
              text: first
                  ? "Enter your password to make a new code."
                  : "Enter your password to make a new code. Your old code "
                        "works until you save the new code.",
            ),
            const SizedBox(height: Space.s600),
            PasswordField(
              controller: this.password,
              focusNode: this.field,
              label: "Password",
              autofocus: true,
              enabled: !stretching,
              errorText: refused,
              onSubmitted: this.make,
            ),
            if (stretching) ...[
              const SizedBox(height: Space.s300),
              Row(
                children: [
                  const Spinner(size: 16),
                  const SizedBox(width: Space.s200),
                  Text(
                    "Checking your password…",
                    style: this.context.fonts.fontUI.copyWith(
                      color: p.fgSecondary,
                    ),
                  ),
                ],
              ),
            ],
            const SizedBox(height: Space.s600),
          ],
          bottom: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              LxFilledButton(
                label: const Text("Make a new code"),
                onTap: stretching || this.password.text.isEmpty
                    ? null
                    : this.make,
              ),
            ],
          ),
        ),
      ),
    );
  }
}
