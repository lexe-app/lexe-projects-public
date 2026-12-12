// What each screen that takes a mailed code shows: the field for the code,
// and where a server that kept the mail shows it.

import 'package:flutter/material.dart';
import 'package:lexe_bot/store.dart' show FakeServer, RemoteServer, Server;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart' show copyText;

/// That a new code was asked for, under the code's field.
const String resentNote = "A new code is on its way.";

/// The field for a code mailed to the user. It takes the code as typed or
/// pasted, as the client ignores its case, spaces and dashes.
class MailedCodeField extends StatelessWidget {
  const MailedCodeField({
    super.key,
    required this.controller,
    this.focusNode,
    this.enabled = true,
    this.errorText,
    this.onSubmitted,
  });

  final TextEditingController controller;
  final FocusNode? focusNode;
  final bool enabled;
  final String? errorText;
  final VoidCallback? onSubmitted;

  @override
  Widget build(BuildContext context) => TextField(
    controller: this.controller,
    focusNode: this.focusNode,
    autofocus: true,
    enabled: this.enabled,
    autocorrect: false,
    enableSuggestions: false,
    autofillHints: const [AutofillHints.oneTimeCode],
    textInputAction: TextInputAction.done,
    onSubmitted: (_) => this.onSubmitted?.call(),
    decoration: InputDecoration(
      labelText: "Code",
      helperText: "Spaces, dashes and case don't matter.",
      helperMaxLines: 2,
      errorText: this.errorText,
      errorMaxLines: 3,
    ),
  );
}

/// Where the code mailed to `email` is, as `server` kept the mail: the
/// fake's code, or the page that shows a server's last mail to the address.
class FakeMailNote extends StatelessWidget {
  const FakeMailNote({super.key, required this.server, required this.email});

  final Server server;
  final String email;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final (note, page) = switch (this.server) {
      FakeServer() => ("Demo: the code is 1234-5678.", null),
      final RemoteServer server => (
        "Mail to this address is kept here, not sent.",
        server.mailPage(this.email),
      ),
    };
    return Container(
      // The copy button brings its own room.
      padding: page == null
          ? const EdgeInsets.all(Space.s300)
          : const EdgeInsets.fromLTRB(Space.s300, Space.s300, 0, Space.s100),
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            note,
            style: Fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size200,
              height: 1.35,
            ),
          ),
          if (page != null)
            Row(
              children: [
                Expanded(
                  child: SelectableText(
                    page,
                    style: Fonts.fontMono.copyWith(
                      color: p.foreground,
                      fontSize: Fonts.size100,
                      height: 1.4,
                    ),
                  ),
                ),
                IconButton(
                  tooltip: "Copy",
                  onPressed: () => copyText(context, page, what: "Address"),
                  icon: const Icon(LxIcons.copy, size: 18),
                ),
              ],
            ),
        ],
      ),
    );
  }
}
