// "Add a computer": what adding and pairing are, the steps to the link that
// `lexebot login` shows on a computer, a field to paste it in, then what the
// computer asks and how it ended.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        AddedAttachState,
        AddingAttachState,
        ApproveAttachIntent,
        AskingAttachState,
        AttachState,
        CancelAttachIntent,
        DeclinedAttachState,
        ExpiredAttachState,
        FailedAttachState,
        OpenAttachIntent,
        OpeningAttachState,
        ReadySessionView,
        WaitingAttachState;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/store.dart'
    show ClientStore, FakeServer, RemoteServer, Server;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show AccountNumber, ScrollableSinglePageBody, Spinner, copyText, openPage;

/// Opens "Add a computer": a page on a phone, a dialog on a wide screen.
Future<void> openAddComputer(BuildContext context, ClientStore store) =>
    openPage(
      context,
      (inDialog) => AddComputerPage(store: store, inDialog: inDialog),
    );

/// The lines to run on a computer for `server`'s deployment: its installer,
/// then the login. The login names the backend, as lexebot may have been
/// installed from another deployment. The fake stands in for staging.
({String install, String login}) _computerCommands(Server server) {
  final origin = switch (server) {
    RemoteServer(:final origin) => origin,
    FakeServer() => "https://staging.lexe.bot",
  };
  return (
    install: "curl -fsSL $origin/releases/install.sh | sh",
    login: "lexebot login --backend $origin",
  );
}

class AddComputerPage extends StatefulWidget {
  const AddComputerPage({
    super.key,
    required this.store,
    this.inDialog = false,
    this.layout,
  });

  final ClientStore store;

  /// Shown in a dialog, which closes, rather than a page, which goes back.
  final bool inDialog;

  /// Places the form inside the Settings detail chrome when supplied.
  final Widget Function(BuildContext, List<Widget>)? layout;

  @override
  State<AddComputerPage> createState() => _AddComputerPageState();
}

class _AddComputerPageState extends State<AddComputerPage> {
  final TextEditingController link = TextEditingController();

  @override
  void dispose() {
    // A flow that ended shows no more once its page closes.
    if (_ended(this.attach)) {
      this.widget.store.dispatch(const CancelAttachIntent());
    }
    this.link.dispose();
    super.dispose();
  }

  AttachState? get attach => switch (this.widget.store.session.value) {
    ReadySessionView(:final account) => account.attach,
    _ => null,
  };

  void paste() {
    this.widget.store.dispatch(OpenAttachIntent(link: this.link.text));
    this.link.clear();
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final inDialog = this.widget.inDialog;
    final body = ValueListenableBuilder(
      valueListenable: this.widget.store.session,
      builder: (context, session, _) {
        final content = switch (session) {
          ReadySessionView(:final account) => this.shown(context, account),
          // Locked or signed out, which the app's gate shows instead.
          _ => const <Widget>[],
        };
        return this.widget.layout?.call(context, content) ??
            ScrollableSinglePageBody(
              useFullWidth: inDialog,
              body: [
                const SizedBox(height: Space.s400),
                ...content,
              ],
            );
      },
    );
    if (this.widget.layout != null) return body;
    return Scaffold(
      backgroundColor: inDialog ? p.surface : p.background,
      appBar: AppBar(
        backgroundColor: inDialog ? p.surface : p.background,
        title: const Text("Add a computer"),
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: "Close",
          onPressed: () => Navigator.of(context).pop(),
          icon: Icon(inDialog ? LxIcons.close : LxIcons.back),
        ),
      ),
      body: body,
    );
  }

  /// What the page shows of the account's flow, or the steps to one.
  List<Widget> shown(BuildContext context, AccountView account) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    final muted = TextStyle(color: p.fgSecondary);
    const gap = SizedBox(height: Space.s300);
    final commands = _computerCommands(store.server);
    return switch (account.attach) {
      null => [
        const _About(),
        const SizedBox(height: Space.s500),
        const Text("1. On the computer, run:"),
        _Command(commands.install),
        gap,
        const Text("2. Then run:"),
        _Command(commands.login),
        gap,
        const Text(
          "3. On this device, open the link that the computer shows, or paste "
          "the link here:",
        ),
        const SizedBox(height: Space.s200),
        this.linkForm(),
      ],
      OpeningAttachState() => [const _Busy("Opening the link")],
      AskingAttachState(:final name) => [
        Text(
          "Add this computer to your account?",
          style: Fonts.fontHeadline.copyWith(fontSize: Fonts.size500),
        ),
        gap,
        Text(name, style: const TextStyle(fontWeight: FontWeight.w600)),
        Wrap(
          spacing: Space.s100,
          children: [const Text("Account"), AccountNumber(account.number)],
        ),
        gap,
        Text(
          "A computer you add can read your chats and act as your agent. Add "
          "only a computer that you are setting up right now.",
          style: muted,
        ),
        gap,
        Wrap(
          spacing: Space.s200,
          children: [
            FilledButton(
              onPressed: () => store.dispatch(const ApproveAttachIntent()),
              child: const Text("Add this computer"),
            ),
            OutlinedButton(
              onPressed: () => store.dispatch(const CancelAttachIntent()),
              child: const Text("Cancel"),
            ),
          ],
        ),
      ],
      WaitingAttachState() => [
        Text(
          "Now look at the computer, which shows your account number, "
          "${account.number}. If the number matches, type yes there.",
        ),
      ],
      AddingAttachState(:final name) => [_Busy("Adding $name")],
      final AttachState end => [
        Text(switch (end) {
          AddedAttachState(:final name) => "Added $name.",
          DeclinedAttachState() =>
            "The answer on the computer wasn't yes, so nothing was added.",
          FailedAttachState(:final error) => error.message,
          _ =>
            "This link is invalid or has expired. Run ${commands.login} "
                "again on the computer.",
        }),
        gap,
        Align(
          alignment: Alignment.centerLeft,
          child: FilledButton(
            onPressed: () {
              store.dispatch(const CancelAttachIntent());
              if (end is AddedAttachState) Navigator.of(context).pop();
            },
            child: const Text("Done"),
          ),
        ),
      ],
    };
  }

  /// The link field and submit button, stacked when large text needs room.
  Widget linkForm() => LayoutBuilder(
    builder: (context, constraints) {
      final field = TextField(
        controller: this.link,
        autocorrect: false,
        enableSuggestions: false,
        style: Fonts.fontMono,
        onSubmitted: (_) => this.paste(),
      );
      final submit = ListenableBuilder(
        listenable: this.link,
        builder: (context, _) => FilledButton(
          onPressed: this.link.text.trim().isEmpty ? null : this.paste,
          child: const Text("Continue", textAlign: TextAlign.center),
        ),
      );
      // Leave space for the link as well as the scaled button label.
      final em = MediaQuery.textScalerOf(context).scale(Fonts.size300);
      if (constraints.maxWidth < 48 + 14 * em) {
        return Column(
          spacing: Space.s200,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [field, submit],
        );
      }
      return Row(
        spacing: Space.s200,
        children: [
          Expanded(child: field),
          submit,
        ],
      );
    },
  );
}

/// Whether `attach` ended, added or not.
bool _ended(AttachState? attach) => switch (attach) {
  AddedAttachState() ||
  DeclinedAttachState() ||
  ExpiredAttachState() ||
  FailedAttachState() => true,
  _ => false,
};

/// What adding a computer and pairing with one are, in the web's words.
class _About extends StatelessWidget {
  const _About();

  @override
  Widget build(BuildContext context) {
    const strong = TextStyle(fontWeight: FontWeight.w600);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Text.rich(
          TextSpan(
            children: [
              TextSpan(text: "Adding", style: strong),
              TextSpan(
                text:
                    " a computer links the computer to your account, so that "
                    "your agent can work there. You add each computer once.",
              ),
            ],
          ),
        ),
        const SizedBox(height: Space.s300),
        Text.rich(
          TextSpan(
            children: [
              const TextSpan(text: "Pairing", style: strong),
              const TextSpan(
                text:
                    " lets one of your devices use that computer. Signing in "
                    "to your account is not enough. This device is paired as "
                    "it adds the computer. To pair another device, run ",
              ),
              TextSpan(text: "lexebot pair", style: Fonts.fontMono),
              const TextSpan(
                text:
                    " on the computer. The computer then shows a code, which "
                    "you enter in Settings on that device.",
              ),
            ],
          ),
        ),
      ],
    );
  }
}

/// A command to run, and a button to copy it.
class _Command extends StatelessWidget {
  const _Command(this.command);

  final String command;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Container(
      margin: const EdgeInsets.only(top: Space.s200),
      padding: const EdgeInsets.only(left: Space.s300),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(LxRadius.r200),
        border: Border.all(color: p.border),
      ),
      child: Row(
        children: [
          Expanded(child: SelectableText(this.command, style: Fonts.fontMono)),
          IconButton(
            tooltip: "Copy",
            onPressed: () =>
                unawaited(copyText(context, this.command, what: "Command")),
            icon: const Icon(LxIcons.copy, size: 18),
          ),
        ],
      ),
    );
  }
}

/// `label`, beside a spinner.
class _Busy extends StatelessWidget {
  const _Busy(this.label);

  final String label;

  @override
  Widget build(BuildContext context) => Row(
    children: [
      const Spinner(),
      const SizedBox(width: Space.s200),
      Flexible(child: Text(this.label)),
    ],
  );
}
