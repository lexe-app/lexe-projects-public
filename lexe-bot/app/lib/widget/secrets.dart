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
        SecretView,
        SetSecretUsesIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/secrets.dart'
    show fieldError, savingWait, secretUses, usesLine;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        ErrorLine,
        InCard,
        PartTitle,
        confirmForGood,
        hintStyle,
        smallButton,
        smallButtonOf;

/// The secrets `home` keeps for its agent to use by name: each with its
/// uses and sites, never a value, and the form that adds one or changes
/// one's uses. A machine home keeps none, which one line says.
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

/// The least width a secret's name and uses take beside Edit and Delete:
/// about what they have beside Delete alone on a phone.
const double _wordsBesideButtons = 200;

class _HomeSecretsState extends State<HomeSecrets> {
  final TextEditingController name = TextEditingController();

  /// The value typed, until the client accepts it or the form closes.
  final TextEditingController value = TextEditingController();
  final TextEditingController sites = TextEditingController();
  final Set<SecretUseView> used = {};

  /// The form open, if one.
  _SecretForm? opened;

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
  /// so it shows here no more, and the form that asked it closes.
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
    this.opened = null;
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

  /// Opens the form that adds a secret, in place of any other.
  void add() {
    this.cancel();
    this.setState(() => this.opened = const _Adding());
  }

  /// Opens the form that edits `secret`'s uses, as they are, in place of
  /// any other.
  void edit(SecretView secret) {
    this.cancel();
    this.setState(() {
      this.opened = _Editing(secret.name);
      for (final choice in secretUses) {
        if (secret.uses.contains(choice.use)) this.used.add(choice.use);
      }
      this.sites.text = secret.sites.join("\n");
    });
  }

  /// The sites serve requests and pages alike.
  bool get hasSites =>
      this.used.contains(SecretUseView.request) ||
      this.used.contains(SecretUseView.page);

  void save() {
    final home = this.widget.home.id;
    final uses = [
      for (final choice in secretUses)
        if (this.used.contains(choice.use)) choice.use,
    ];
    final sites = this.hasSites ? this.sites.text : "";
    if (this.opened case _Editing(:final name)) {
      this.widget.dispatch(
        SetSecretUsesIntent(home: home, name: name, uses: uses, sites: sites),
      );
      return;
    }
    this.pending = true;
    this.widget.dispatch(
      PutSecretIntent(
        home: home,
        name: this.name.text.trim(),
        value: this.value.text,
        uses: uses,
        sites: sites,
      ),
    );
  }

  Future<void> delete(SecretView secret) async {
    final sure = await confirmForGood(
      this.context,
      title: "Delete ${secret.name}?",
      body:
          "${this.widget.home.name} deletes the value of ${secret.name}, so "
          "your agent can no longer use ${secret.name}. A request or a "
          "program that needs ${secret.name} then fails.",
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
    final padding = InCard.margin(
      context,
      const EdgeInsets.fromLTRB(48, 0, Space.s200, Space.s300),
    );
    if (home.kind != HomeKind.cloud) {
      return Padding(
        padding: padding,
        child: Text("Only Cloud keeps secrets.", style: hintStyle(context)),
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
          const PartTitle("Secrets"),
          const SizedBox(height: Space.s200),
          Text(
            "Secrets are keys and tokens that your agent uses by name. Add a "
            "secret here, never in a chat.",
            style: hintStyle(context),
          ),
          if (home.secrets.kept.isEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: Text("None yet.", style: secondary),
            ),
          for (final secret in home.secrets.kept)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: LayoutBuilder(
                builder: (context, constraints) => this.secretRow(
                  secret,
                  width: constraints.maxWidth,
                  saving: saving,
                  deleting: saving && deleting && change.name == secret.name,
                  secondary: secondary,
                ),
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
          if (this.opened case final opened?)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: this.form(
                opened,
                saving: saving,
                put: deleting ? null : change,
              ),
            ),
          if (this.opened == null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: OutlinedButton(
                onPressed: saving ? null : this.add,
                style: smallButtonOf(context),
                child: const Text("Add a secret"),
              ),
            ),
        ],
      ),
    );
  }

  /// The row of `secret`, `width` wide: its name and uses, then Edit, if
  /// the home takes a change of uses, and Delete. Where Edit and Delete
  /// beside the words would leave them narrower than
  /// [_wordsBesideButtons], the two go on a line of their own under them.
  Widget secretRow(
    SecretView secret, {
    required double width,
    required bool saving,
    required bool deleting,
    required TextStyle secondary,
  }) {
    final p = LxPalette.of(this.context);
    final edits = this.widget.home.secrets.setsUses;
    // Both buttons are at most as wide as `smallButton` makes the narrowest,
    // which their words fit in.
    final button = smallButton.minimumSize!.resolve(const {})!.width;
    // The icon and its gap, then the two buttons, each after a gap.
    final words = width - 18 - 3 * Space.s200 - 2 * button;
    final under = edits && words < _wordsBesideButtons;
    final buttons = [
      if (edits) ...[
        OutlinedButton(
          onPressed: saving ? null : () => this.edit(secret),
          style: smallButtonOf(this.context),
          child: const Text("Edit"),
        ),
        const SizedBox(width: Space.s200),
      ],
      OutlinedButton(
        onPressed: saving ? null : () => this.delete(secret),
        style: smallButtonOf(this.context),
        child: Text(deleting ? "Deleting…" : "Delete"),
      ),
    ];
    return Row(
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
              if (under) ...[
                const SizedBox(height: Space.s200),
                Row(children: buttons),
              ],
            ],
          ),
        ),
        if (!under) ...[const SizedBox(width: Space.s200), ...buttons],
      ],
    );
  }

  /// The form `opened`, which adds a secret or edits one's uses, with
  /// `put`'s refusals by their fields.
  Widget form(
    _SecretForm opened, {
    required bool saving,
    required SecretChangeView? put,
  }) {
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
    final editing = switch (opened) {
      _Editing(:final name) => name,
      _Adding() => null,
    };
    // A refusal of no field the form shows: an edit has no name's.
    final general =
        error(null) ?? (editing != null ? error(SecretFieldView.name) : null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          editing != null ? "Edit $editing" : "Add a secret",
          style: Fonts.fontUI.copyWith(
            fontSize: Fonts.size200,
            fontVariations: [Fonts.weightMedium],
          ),
        ),
        if (editing != null) ...[
          const SizedBox(height: Space.s100),
          Text("The value stays as it is.", style: secondary),
        ],
        const SizedBox(height: Space.s300),
        if (editing == null) ...[
          TextField(
            controller: this.name,
            autocorrect: false,
            enableSuggestions: false,
            autofillHints: null,
            decoration: InputDecoration(
              labelText: "Name",
              hintText: "stripe-key",
              helperText:
                  "Use lowercase letters, digits and hyphens. Your agent "
                  "calls the secret by this name.",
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
                  : "lexe.bot never shows the value again, here or "
                        "anywhere.",
              errorText: error(SecretFieldView.value),
              errorMaxLines: 3,
            ),
          ),
          const SizedBox(height: Space.s300),
        ],
        Text(
          "Where your agent may use the secret",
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
                    ? "For a page, enter the page's exact site, such as "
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
              style: smallButtonOf(this.context),
              child: Text(saving ? "Saving…" : "Save"),
            ),
            TextButton(
              onPressed: this.cancel,
              style: smallButtonOf(this.context),
              child: const Text("Cancel"),
            ),
          ],
        ),
      ],
    );
  }
}

/// The form open under a home's secrets.
sealed class _SecretForm {
  const _SecretForm();
}

/// The form that adds a secret.
final class _Adding extends _SecretForm {
  const _Adding();
}

/// The form that edits the uses of secret `name`.
final class _Editing extends _SecretForm {
  const _Editing(this.name);

  final String name;
}
