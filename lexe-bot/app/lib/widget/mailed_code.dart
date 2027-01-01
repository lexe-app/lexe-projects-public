// What each screen that takes a mailed code shows: the field for the code,
// and where a server that kept the mail shows it. And the dialog for a code
// that its mail's link brought with no such screen up.

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart';
import 'package:lexe_bot/code_link.dart' show CodeLinks;
import 'package:lexe_bot/store.dart' show FakeServer, RemoteServer, Server;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart' show AppAlertDialog, copyText;

/// That a new code was asked for, under the code's field.
const String resentNote = "A new code is on its way.";

/// The field for a code mailed to the user. It takes the code as typed or
/// pasted, as the client ignores its case, spaces and dashes. A code from
/// its mail's link replaces what it holds, for the user to send.
class MailedCodeField extends StatefulWidget {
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
  State<MailedCodeField> createState() => _MailedCodeFieldState();
}

class _MailedCodeFieldState extends State<MailedCodeField> {
  late final CodeLinks? links;

  @override
  void initState() {
    super.initState();
    this.links = CodeLinks.maybeOf(this.context)?..addStep(this.fill);
  }

  @override
  void dispose() {
    this.links?.removeStep(this.fill);
    super.dispose();
  }

  void fill(String code) => this.widget.controller.value = TextEditingValue(
    text: code,
    selection: TextSelection.collapsed(offset: code.length),
  );

  @override
  Widget build(BuildContext context) => TextField(
    controller: this.widget.controller,
    focusNode: this.widget.focusNode,
    autofocus: true,
    enabled: this.widget.enabled,
    autocorrect: false,
    enableSuggestions: false,
    autofillHints: const [AutofillHints.oneTimeCode],
    textInputAction: TextInputAction.done,
    onSubmitted: (_) => this.widget.onSubmitted?.call(),
    decoration: InputDecoration(
      labelText: "Code",
      helperText: "Spaces, dashes and case don't matter.",
      helperMaxLines: 2,
      errorText: this.widget.errorText,
      errorMaxLines: 3,
    ),
  );
}

/// Shows `code`, from its mail's link, to copy to where it was asked for. A
/// newer code replaces it in place.
Future<void> showMailedCode(
  BuildContext context,
  ValueListenable<String> code,
) => showDialog<void>(
  context: context,
  builder: (context) => AppAlertDialog(
    title: const Text("Your code"),
    content: SizedBox(
      width: 380,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          ValueListenableBuilder(
            valueListenable: code,
            builder: (context, code, _) => Row(
              children: [
                Expanded(
                  child: SelectableText(
                    code,
                    style: Fonts.fontMono.copyWith(
                      color: LxPalette.of(context).foreground,
                      fontSize: Fonts.size500,
                    ),
                  ),
                ),
                TextButton.icon(
                  onPressed: () => copyText(context, code, what: "Code"),
                  icon: const Icon(LxIcons.copy, size: 16),
                  label: const Text("Copy"),
                ),
              ],
            ),
          ),
          const SizedBox(height: Space.s300),
          Text(
            "This app isn't waiting for a code. Enter this code in the app "
            "where you requested it.",
            style: context.fonts.fontUI.copyWith(
              color: LxPalette.of(context).fgSecondary,
              height: 1.4,
            ),
          ),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text("Close"),
      ),
    ],
  ),
);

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
            style: context.fonts.fontUI.copyWith(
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
