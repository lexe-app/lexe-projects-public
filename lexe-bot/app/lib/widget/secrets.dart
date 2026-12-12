// The secrets a cloud home keeps for its agent, under the home in
// Settings.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CreditsView,
        DeleteSecretIntent,
        DismissSecretChangeIntent,
        DoneSecretChangeState,
        FailedSecretChangeState,
        HomeKind,
        HomeView,
        Intent,
        PutSecretIntent,
        SavingSecretChangeState,
        SecretChangeView,
        SecretFieldView,
        SecretUseView,
        SecretView;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/secrets.dart'
    show fieldError, savingWait, secretUses, usesLine;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show ErrorLine, confirmForGood, smallButton;

/// The secrets `home` keeps for its agent to use by name: each with its
/// uses and sites, never a value, and the form that adds one. A machine
/// home keeps none, which one line says.
class HomeSecrets extends StatefulWidget {
  const HomeSecrets({
    super.key,
    required this.home,
    required this.credits,
    required this.dispatch,
  });

  final HomeView home;
  final CreditsView? credits;
  final ValueChanged<Intent> dispatch;

  @override
  State<HomeSecrets> createState() => _HomeSecretsState();
}

class _HomeSecretsState extends State<HomeSecrets> {
  final TextEditingController name = TextEditingController();

  /// The value typed, until the client accepts it or the form closes.
  final TextEditingController value = TextEditingController();
  final TextEditingController sites = TextEditingController();
  final Set<SecretUseView> used = {};
  bool adding = false;

  /// A save whose value the client hasn't accepted yet.
  bool pending = false;

  @override
  void initState() {
    super.initState();
    this.settle();
  }

  @override
  void didUpdateWidget(HomeSecrets oldWidget) {
    super.didUpdateWidget(oldWidget);
    this.settle();
  }

  @override
  void dispose() {
    this.name.dispose();
    this.value.dispose();
    this.sites.dispose();
    super.dispose();
  }

  /// The client has the value of a put to send, so the form lets go of it,
  /// whatever the home answers. A change the home made shows in the list,
  /// so it shows here no more, and a put's form closes.
  void settle() {
    final change = this.widget.home.secrets.change;
    if (this.pending && change != null && !change.deleting && change.accepted) {
      this.pending = false;
      this.value.clear();
    }
    if (change == null || change.state is! DoneSecretChangeState) return;
    if (!change.deleting) this.close();
    final home = this.widget.home.id;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) {
        this.widget.dispatch(DismissSecretChangeIntent(home: home));
      }
    });
  }

  void close() {
    this.adding = false;
    this.name.clear();
    this.value.clear();
    this.sites.clear();
    this.used.clear();
  }

  void cancel() {
    final change = this.widget.home.secrets.change;
    this.setState(this.close);
    if (change != null &&
        !change.deleting &&
        change.state is! SavingSecretChangeState) {
      this.widget.dispatch(
        DismissSecretChangeIntent(home: this.widget.home.id),
      );
    }
  }

  /// The sites serve requests and pages alike.
  bool get hasSites =>
      this.used.contains(SecretUseView.request) ||
      this.used.contains(SecretUseView.page);

  void save() {
    this.pending = true;
    this.widget.dispatch(
      PutSecretIntent(
        home: this.widget.home.id,
        name: this.name.text.trim(),
        value: this.value.text,
        uses: [
          for (final choice in secretUses)
            if (this.used.contains(choice.use)) choice.use,
        ],
        sites: this.hasSites ? this.sites.text : "",
      ),
    );
  }

  Future<void> delete(SecretView secret) async {
    final sure = await confirmForGood(
      this.context,
      title: "Delete ${secret.name}?",
      body:
          "${this.widget.home.name} forgets its value, and your agent can no "
          "longer use it. A request or a program that needs it then fails.",
      action: "Delete",
    );
    if (!sure) return;
    this.widget.dispatch(
      DeleteSecretIntent(home: this.widget.home.id, name: secret.name),
    );
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final home = this.widget.home;
    final secondary = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
    final padding = const EdgeInsets.fromLTRB(48, 0, Space.s200, Space.s300);
    if (home.kind != HomeKind.cloud) {
      return Padding(
        padding: padding,
        child: Text(
          "Only lexe.bot's cloud home keeps secrets.",
          style: secondary,
        ),
      );
    }

    final change = home.secrets.change;
    final saving = change?.state is SavingSecretChangeState;
    final wait = saving ? savingWait(home, this.widget.credits) : null;
    final deleting = change != null && change.deleting;
    final unDeleted = deleting ? fieldError(change, null) : null;
    return Padding(
      padding: padding,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            "Secrets",
            style: Fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size100,
              fontVariations: [Fonts.weightSemiBold],
            ),
          ),
          const SizedBox(height: Space.s200),
          Text(
            "Keys and tokens your agent uses by name. Add one here, never in "
            "a chat.",
            style: secondary,
          ),
          if (home.secrets.kept.isEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: Text("None yet.", style: secondary),
            ),
          for (final secret in home.secrets.kept)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(top: 2),
                    child: Icon(LxIcons.key, size: 18, color: p.fgSecondary),
                  ),
                  const SizedBox(width: Space.s200),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          secret.name,
                          style: Fonts.fontUI.copyWith(
                            fontSize: Fonts.size200,
                            fontVariations: [Fonts.weightMedium],
                          ),
                        ),
                        Text(usesLine(secret), style: secondary),
                      ],
                    ),
                  ),
                  const SizedBox(width: Space.s200),
                  OutlinedButton(
                    onPressed: saving ? null : () => this.delete(secret),
                    style: smallButton,
                    child: Text(
                      saving && deleting && change.name == secret.name
                          ? "Deleting…"
                          : "Delete",
                    ),
                  ),
                ],
              ),
            ),
          if (unDeleted != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: ErrorLine(unDeleted),
            ),
          if (wait != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: Semantics(
                liveRegion: true,
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Icon(LxIcons.cloud, size: 18, color: p.fgSecondary),
                    const SizedBox(width: Space.s200),
                    Expanded(child: Text(wait, style: secondary)),
                  ],
                ),
              ),
            ),
          Padding(
            padding: const EdgeInsets.only(top: Space.s300),
            child: this.adding
                ? this.form(saving: saving, put: deleting ? null : change)
                : OutlinedButton(
                    onPressed: saving
                        ? null
                        : () => this.setState(() => this.adding = true),
                    style: smallButton,
                    child: const Text("Add a secret"),
                  ),
          ),
        ],
      ),
    );
  }

  /// The form that adds a secret, with `put`'s refusals by their fields.
  Widget form({required bool saving, required SecretChangeView? put}) {
    final p = LxPalette.of(this.context);
    final secondary = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
    String? error(SecretFieldView? field) => fieldError(put, field);
    // A put whose value the form let go of failed: it is to be typed again.
    final retype =
        put != null && put.accepted && put.state is FailedSecretChangeState;
    final uses = error(SecretFieldView.uses);
    final general = error(null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          "Add a secret",
          style: Fonts.fontUI.copyWith(
            fontSize: Fonts.size200,
            fontVariations: [Fonts.weightMedium],
          ),
        ),
        const SizedBox(height: Space.s300),
        TextField(
          controller: this.name,
          autocorrect: false,
          enableSuggestions: false,
          autofillHints: null,
          decoration: InputDecoration(
            labelText: "Name",
            hintText: "stripe-key",
            helperText:
                "Lowercase letters, digits and hyphens. Your agent calls it "
                "by this name.",
            helperMaxLines: 2,
            errorText: error(SecretFieldView.name),
            errorMaxLines: 3,
          ),
        ),
        const SizedBox(height: Space.s300),
        // Not a login: nothing is to offer to keep it, or to learn it.
        TextField(
          controller: this.value,
          obscureText: true,
          autocorrect: false,
          enableSuggestions: false,
          enableIMEPersonalizedLearning: false,
          autofillHints: null,
          keyboardType: TextInputType.visiblePassword,
          decoration: InputDecoration(
            labelText: "Value",
            helperText: retype
                ? "Type the value again."
                : "Never shown again, here or anywhere.",
            errorText: error(SecretFieldView.value),
            errorMaxLines: 3,
          ),
        ),
        const SizedBox(height: Space.s300),
        Text(
          "Where your agent may use it",
          style: Fonts.fontUI.copyWith(
            fontSize: Fonts.size200,
            fontVariations: [Fonts.weightMedium],
          ),
        ),
        for (final choice in secretUses) ...[
          CheckboxListTile(
            value: this.used.contains(choice.use),
            onChanged: (ticked) => this.setState(
              () => ticked ?? false
                  ? this.used.add(choice.use)
                  : this.used.remove(choice.use),
            ),
            controlAffinity: ListTileControlAffinity.leading,
            contentPadding: EdgeInsets.zero,
            dense: true,
            title: Text(choice.label),
            subtitle: Text(choice.line, style: secondary),
          ),
        ],
        if (this.hasSites)
          Padding(
            padding: const EdgeInsets.only(bottom: Space.s200),
            child: TextField(
              controller: this.sites,
              minLines: 2,
              maxLines: null,
              keyboardType: TextInputType.multiline,
              autocorrect: false,
              enableSuggestions: false,
              decoration: InputDecoration(
                labelText: "Sites, one per line",
                hintText: "api.example.com",
                helperText: this.used.contains(SecretUseView.page)
                    ? "For a page, the exact site it is on, such as "
                          "accounts.example.com."
                    : null,
                helperMaxLines: 2,
                errorText: error(SecretFieldView.sites),
                errorMaxLines: 3,
              ),
            ),
          ),
        if (uses != null) ErrorLine(uses),
        if (general != null)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: ErrorLine(general),
          ),
        const SizedBox(height: Space.s300),
        Wrap(
          spacing: Space.s200,
          runSpacing: Space.s200,
          children: [
            FilledButton(
              onPressed: saving ? null : this.save,
              style: smallButton,
              child: Text(saving ? "Saving…" : "Save"),
            ),
            TextButton(
              onPressed: this.cancel,
              style: smallButton,
              child: const Text("Cancel"),
            ),
          ],
        ),
      ],
    );
  }
}
