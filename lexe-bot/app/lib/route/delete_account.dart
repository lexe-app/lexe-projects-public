// Deleting the account, at once and for good: while Apple renews the plan,
// that Apple keeps charging for it until it is cancelled there; what it
// deletes; and the password that confirms it. The web says the same words.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountDeletion,
        ActivePlanStanding,
        CreditsView,
        DeletingAccountDeletion,
        DisconnectingAccountDeletion,
        HomeKind,
        HomeView,
        NoComputerHomeState,
        ReadySessionView,
        RefusedAccountDeletion,
        StretchingAccountDeletion;
import 'package:flutter/material.dart';
import 'package:lexe_bot/apple.dart' show manageAtApple;
import 'package:lexe_bot/credits.dart' show appleRenews, planPayer, renews;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxColors, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show AppAlertDialog, PasswordField, Spinner;
import 'package:lexe_bot/widget/payment.dart' show Callout, CreditButton;

/// Opens the confirm screen that deletes the account.
Future<void> confirmDeleteAccount(BuildContext context, ClientStore store) =>
    showDialog<void>(
      context: context,
      builder: (context) => _DeleteAccountDialog(store: store),
    );

/// What the delete screen says while Apple renews the plan, as deleting the
/// account doesn't cancel Apple's subscription.
const appleKeepsCharging =
    "Apple keeps charging for the plan until you cancel it in your App Store "
    "subscriptions.";

/// What deleting the account deletes, a line each, only those that apply.
List<String> deletedLines(
  List<HomeView> homes,
  CreditsView? credits, {
  DateTime? now,
}) {
  final wallets = credits?.methods.wallets.length ?? 0;
  return [
    "Your chats and routines, on every device.",
    if (homes.any(
      (home) =>
          home.kind == HomeKind.cloud && home.state is! NoComputerHomeState,
    ))
      "Cloud's computer and every file on that computer.",
    if (homes.any((home) => home.kind == HomeKind.machine))
      "lexe.bot on your own computers stops working. The files on those "
          "computers stay.",
    if (credits != null && credits.balanceMicro > 0)
      "Your balance of ${credits.balance}, which isn't refunded.",
    if (credits?.plan?.standing case ActivePlanStanding(:final until))
      "The rest of your plan, paid until "
          "${date_format.formatDay(until * 1000, now: now)}, which isn't "
          "refunded.",
    if (credits != null && credits.methods.card != null)
      renews(credits) && planPayer(credits)?.key == "card"
          ? "Your saved payment method, and the plan's renewal."
          : "Your saved payment method.",
    if (wallets == 1)
      "lexe.bot's connection to your wallet. Revoke the connection in your "
          "wallet too.",
    if (wallets > 1)
      "lexe.bot's connections to your wallets. Revoke the connections in "
          "your wallets too.",
  ];
}

class _DeleteAccountDialog extends StatefulWidget {
  const _DeleteAccountDialog({required this.store});

  final ClientStore store;

  @override
  State<_DeleteAccountDialog> createState() => _DeleteAccountDialogState();
}

class _DeleteAccountDialogState extends State<_DeleteAccountDialog> {
  final TextEditingController password = TextEditingController();
  final FocusNode field = FocusNode();

  /// The deletion as last seen, to tell a new refusal.
  AccountDeletion? seen;

  @override
  void initState() {
    super.initState();
    this.seen = this.deletion;
    this.widget.store.session.addListener(this.onSession);
  }

  @override
  void dispose() {
    this.widget.store.session.removeListener(this.onSession);
    this.password.dispose();
    this.field.dispose();
    super.dispose();
  }

  AccountDeletion? get deletion => switch (this.widget.store.session.value) {
    ReadySessionView(:final account) => account.deletion,
    _ => null,
  };

  /// Focuses the field again on each new refusal, once it is enabled.
  void onSession() {
    final deletion = this.deletion;
    if (deletion is RefusedAccountDeletion && deletion != this.seen) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (this.mounted) this.field.requestFocus();
      });
    }
    this.seen = deletion;
  }

  /// Sends the password, emptying the field before anything else can read
  /// it.
  void delete() {
    final password = this.password.text;
    this.password.clear();
    this.widget.store.dispatch(rs.DeleteAccountIntent(password: password));
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    final body = Fonts.fontUI.copyWith(color: p.foreground, height: 1.4);
    return ListenableBuilder(
      listenable: Listenable.merge([
        store.session,
        store.homes,
        store.credits,
        this.password,
      ]),
      builder: (context, _) {
        final deletion = this.deletion;
        final status = switch (deletion) {
          StretchingAccountDeletion() => "Checking your password…",
          DisconnectingAccountDeletion() =>
            "Disconnecting your mail and calendar…",
          DeletingAccountDeletion() => "Deleting your account…",
          _ => null,
        };
        final working = status != null;
        final refused = switch (deletion) {
          RefusedAccountDeletion(:final error) => error.message,
          _ => null,
        };
        final lines = deletedLines(store.homes.value, store.credits.value);

        return PopScope(
          canPop: !working,
          // Leaving clears a refusal. Once the account is gone, the session
          // has left `ready`, and there is none to clear.
          onPopInvokedWithResult: (didPop, _) {
            if (didPop && store.session.value is ReadySessionView) {
              store.dispatch(const rs.DismissAccountDeletionIntent());
            }
          },
          child: AppAlertDialog(
            title: const Text("Delete your account"),
            scrollable: true,
            content: SizedBox(
              width: 420,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (store.credits.value case final credits?
                      when appleRenews(credits)) ...[
                    Callout(
                      lines: const [appleKeepsCharging],
                      bad: false,
                      inDialog: true,
                      children: [
                        Padding(
                          padding: const EdgeInsets.only(top: Space.s100),
                          child: Align(
                            alignment: Alignment.centerLeft,
                            child: CreditButton(
                              label: "Manage subscriptions",
                              onPressed: () => unawaited(manageAtApple(store)),
                              small: true,
                            ),
                          ),
                        ),
                      ],
                    ),
                    const SizedBox(height: Space.s400),
                  ],
                  Text(
                    "Deleting your lexe.bot account happens now and can't be "
                    "undone.",
                    style: body,
                  ),
                  const SizedBox(height: Space.s400),
                  Text(
                    "What is deleted",
                    style: body.copyWith(
                      fontVariations: [Fonts.weightSemiBold],
                    ),
                  ),
                  for (final line in lines)
                    Padding(
                      padding: const EdgeInsets.only(top: Space.s200),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text("•", style: body.copyWith(color: p.fgSecondary)),
                          const SizedBox(width: Space.s200),
                          Expanded(child: Text(line, style: body)),
                        ],
                      ),
                    ),
                  const SizedBox(height: Space.s400),
                  Text(
                    "Lexe keeps the record of your payments, under your "
                    "account number alone.",
                    style: body.copyWith(
                      color: p.fgSecondary,
                      fontSize: Fonts.size200,
                    ),
                  ),
                  const SizedBox(height: Space.s500),
                  PasswordField(
                    controller: this.password,
                    focusNode: this.field,
                    label: "Password",
                    enabled: !working,
                    errorText: refused,
                  ),
                  if (status != null) ...[
                    const SizedBox(height: Space.s300),
                    Row(
                      children: [
                        const Spinner(size: 16),
                        const SizedBox(width: Space.s200),
                        Flexible(child: Text(status, style: body)),
                      ],
                    ),
                  ],
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: working ? null : () => Navigator.of(context).pop(),
                child: const Text("Cancel"),
              ),
              FilledButton(
                onPressed: working || this.password.text.isEmpty
                    ? null
                    : this.delete,
                style: FilledButton.styleFrom(
                  backgroundColor: p.error,
                  foregroundColor: LxColors.grey1000,
                  minimumSize: const Size(96, 44),
                ),
                child: const Text("Delete account"),
              ),
            ],
          ),
        );
      },
    );
  }
}
