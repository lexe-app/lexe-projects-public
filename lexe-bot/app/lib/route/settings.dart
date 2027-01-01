import 'dart:async' show StreamSubscription, unawaited;
import 'dart:math' show min;

import 'package:app_rs_dart/ffi/app_rs.dart' as app_rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ApprovalMode,
        AwaitingCodeEmailChange,
        CheckingDepositView,
        ConfirmingEmailChange,
        CreditsView,
        DepositView,
        EmailChange,
        ErrorKind,
        ErrorView,
        FailedNotKeptReason,
        HomeKind,
        HomeView,
        InForceSandboxView,
        KeptDepositView,
        NeverOpenedNotKeptReason,
        NoCloudHomeDepositView,
        NotKeptDepositView,
        OffSandboxView,
        PasswordChangedUpdate,
        ReadySessionView,
        RefusedEmailChange,
        RemovingEmailChange,
        SendMode,
        SendingEmailChange,
        SendingRecoveryChange,
        SettingsView,
        ShowingRecoveryChange,
        WaitingNotKeptReason,
        WorkingDepositView;
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart' show FocusSemanticEvent;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:lexe_bot/about.dart' show zoneName;
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/connections.dart'
    show listed, sentence, showsConnections;
import 'package:lexe_bot/connectors.dart' show toolCount, updateLine;
import 'package:lexe_bot/credits_simple.dart' show creditNumber;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/models.dart'
    show hasPrices, modelChoices, modelsCaption;
import 'package:lexe_bot/privacy.dart' show privacyModels, unlockedChoice;
import 'package:lexe_bot/route/add_computer.dart' show AddComputerPage;
import 'package:lexe_bot/route/credits.dart' show CreditsPage, openCredits;
import 'package:lexe_bot/route/debug.dart' show openDebug;
import 'package:lexe_bot/route/delete_account.dart' show confirmDeleteAccount;
import 'package:lexe_bot/route/recovery_code.dart' show openReplaceRecoveryCode;
import 'package:lexe_bot/route/routines.dart' show RoutinesContent, editRoutine;
import 'package:lexe_bot/route/signed_out.dart' show confirmSignOut;
import 'package:lexe_bot/route/verification.dart'
    show verificationIntro, verificationParts;
import 'package:lexe_bot/send_key.dart' show SendKey, SendWith;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, LxBreakpoints, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/about.dart' show AboutFields, AboutYou;
import 'package:lexe_bot/widget/components.dart'
    show
        AddressText,
        AppAlertDialog,
        Description,
        DoneNote,
        ErrorLine,
        ErrorMessage,
        ErrorMessageSection,
        InCard,
        OptionList,
        PartHeading,
        PasswordField,
        PasswordVerdict,
        Spinner,
        WholeWords,
        announce,
        bareAccountNumber,
        confirmForGood,
        copyText,
        hintStyle,
        isDesktop,
        smallButton,
        smallOutlined,
        textWidths;
import 'package:lexe_bot/widget/connections.dart' show HomeConnections;
import 'package:lexe_bot/widget/effort.dart' show EffortPicker;
import 'package:lexe_bot/widget/feedback.dart' show shareFeedback;
import 'package:lexe_bot/widget/five_taps.dart' show FiveTaps;
import 'package:lexe_bot/widget/homes.dart'
    show
        DiskRow,
        HomeTile,
        computerDeleted,
        homeIcon,
        newComputer,
        offeredWake,
        removing,
        restartToUpdate,
        showPairDialog,
        showRemoveHomeDialog;
import 'package:lexe_bot/widget/mailed_code.dart'
    show FakeMailNote, MailedCodeField, resentNote;
import 'package:lexe_bot/widget/memory.dart' show HomeMemory;
import 'package:lexe_bot/widget/models.dart'
    show ModelChoice, openModelPrices, pricesItem;
import 'package:lexe_bot/widget/pick_menu.dart'
    show PickCaption, PickRow, PickWaits;
import 'package:lexe_bot/widget/secrets.dart' show HomeSecrets;
import 'package:lexe_bot/widget/shared_link.dart' show CopyLink;
import 'package:lexe_bot/widget/sync.dart' show erasesEntries;

part 'settings_overview.dart';
part 'settings_details.dart';

const _homeUnavailable = "Home unavailable";
const _loadingSettings = "Loading settings";
const _outsideTeeReaders =
    "The model’s host can read the chat when it runs outside a TEE.";

/// Opens Settings, optionally at a home, editor or the You card.
Future<void> openSettings(
  BuildContext context,
  ClientStore store, {
  required ValueChanged<String?> onChat,
  String? homeOf,
  String? memoryOf,
  bool sharedLinks = false,
  bool about = false,
  bool verification = false,
  bool privacy = false,
  bool email = false,
}) => _SettingsRoutes(store, onChat).overview(
  context,
  homeOf: homeOf,
  memoryOf: memoryOf,
  sharedLinks: sharedLinks,
  about: about,
  verification: verification,
  privacy: privacy,
  email: email,
);

/// Opens the Verification detail in Settings.
Future<void> openVerification(BuildContext context, ClientStore store) =>
    openSettings(context, store, onChat: store.openChat, verification: true);

/// The app's version, once the settings come, with `onFive` on five taps.
class _Version extends StatelessWidget {
  const _Version({required this.store, required this.onFive});

  final ClientStore store;
  final VoidCallback onFive;

  @override
  Widget build(BuildContext context) {
    final settings = this.store.settings.value;
    if (settings == null) return const SizedBox.shrink();
    return FiveTaps(
      onFive: this.onFive,
      child: WholeWords(
        settings.version,
        style: Fonts.fontUI.copyWith(
          color: LxPalette.of(context).fgSecondary,
          fontSize: Fonts.size200,
        ),
      ),
    );
  }
}

class _SharedLinks extends StatelessWidget {
  const _SharedLinks({required this.store, required this.shares});

  final ClientStore store;
  final List<rs.ShareView> shares;

  Future<void> stop(BuildContext context, rs.ShareView share) async {
    final effect = share.stopNotice ?? "The link will stop working.";
    final confirmed = await confirmForGood(
      context,
      scrollable: true,
      title: "Stop sharing ${share.fileName}?",
      body: "$effect Anyone who already saved a copy keeps it.",
      action: "Stop sharing",
    );
    if (!confirmed || !context.mounted) return;
    this.store.dispatch(
      rs.StopShareIntent(id: share.id, revision: share.revision),
    );
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Space.s400,
        children: [
          if (this.shares.isEmpty)
            const Description("In Files, open a file’s menu and choose Share."),
          for (final share in this.shares) this.row(context, share),
        ],
      ),
    ],
  );

  Widget row(BuildContext context, rs.ShareView share) {
    final home = this.store.home(share.home)?.name ?? _homeUnavailable;
    final when = date_format.formatDayAndTime(share.publishedAt);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Space.s100,
      children: [
        Text(share.fileName),
        Description("$home · $when"),
        Wrap(
          spacing: Space.s200,
          children: [
            CopyLink(share),
            if (!share.stopping)
              OutlinedButton(
                onPressed: () => this.stop(context, share),
                style: smallButton,
                child: const Text("Stop sharing"),
              ),
          ],
        ),
      ],
    );
  }
}

/// Inset for the recovery code controls outside a detail card.
const EdgeInsets _partPadding = EdgeInsets.fromLTRB(
  Space.s400,
  Space.s100,
  Space.s400,
  Space.s300,
);

/// Reveals and focuses a Settings control or heading.
class _Place extends StatefulWidget {
  const _Place({super.key, required this.reveal, required this.child});

  /// Goes here once built, as Settings opened at it.
  final bool reveal;

  final Widget child;

  @override
  State<_Place> createState() => _PlaceState();
}

class _PlaceState extends State<_Place> {
  /// Out of Tab's order: Tab goes on from here once the page goes here.
  final FocusNode focus = FocusNode(skipTraversal: true);

  @override
  void initState() {
    super.initState();
    if (!this.widget.reveal) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) unawaited(this.go());
    });
  }

  @override
  void dispose() {
    this.focus.dispose();
    super.dispose();
  }

  /// Scrolls the page until this is at its top, or as far as the page
  /// goes, smoothly unless the device asks for less motion, and moves the
  /// focus here, for the keyboard and a screen reader to go on from here.
  Future<void> go({bool animate = true}) async {
    this.focus.requestFocus();
    final still = !animate || MediaQuery.disableAnimationsOf(this.context);
    await Scrollable.ensureVisible(
      this.context,
      duration: still ? Duration.zero : const Duration(milliseconds: 300),
      curve: Curves.easeOutCubic,
    );
    // Once a frame has shown it there, where a screen reader can focus it.
    await WidgetsBinding.instance.endOfFrame;
    if (!this.mounted) return;
    this.context.findRenderObject()?.sendSemanticsEvent(
      const FocusSemanticEvent(),
    );
  }

  @override
  Widget build(BuildContext context) => Semantics(
    // A node of its own, which a screen reader can be sent to.
    container: true,
    child: Focus(
      focusNode: this.focus,
      // Not a node of its own, which would split that of a tile, which
      // takes focus itself.
      includeSemantics: false,
      child: this.widget.child,
    ),
  );
}

/// Makes or replaces the account's recovery code and shows the result.
class RecoveryCodeSetting extends StatefulWidget {
  const RecoveryCodeSetting({
    super.key,
    required this.store,
    required this.account,
  });

  final ClientStore store;
  final AccountView account;

  @override
  State<RecoveryCodeSetting> createState() => _RecoveryCodeSettingState();
}

/// Whether lexe.bot took a new recovery code, as its replacement ended.
enum _Taken { yes, maybe }

class _RecoveryCodeSettingState extends State<RecoveryCodeSetting> {
  static const String replacedNote = "New recovery code saved";
  static const String maybeNote =
      "lexe.bot may have saved your new recovery code. Keep the new code, or "
      "make another code to be sure.";

  /// Whether lexe.bot took a new code since this row last opened the
  /// replacement: maybe, once it was left after a send went unanswered.
  _Taken? taken;

  @override
  void didUpdateWidget(RecoveryCodeSetting old) {
    super.didUpdateWidget(old);
    if (this.widget.account.recoveryChange != null) return;
    final taken = switch (old.account.recoveryChange) {
      SendingRecoveryChange() => _Taken.yes,
      ShowingRecoveryChange(maybeTaken: true) => _Taken.maybe,
      _ => null,
    };
    if (taken == null) return;
    this.taken = taken;
    announce(this.context, taken == _Taken.yes ? replacedNote : maybeNote);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final first = this.widget.account.noRecoveryCode;
    final warning = this.taken == _Taken.maybe
        ? maybeNote
        : first
        ? "Your old recovery code no longer works. Make a new code."
        : null;
    // Under its title, which names it: why, then a button, as the password's
    // part has.
    return Padding(
      padding: InCard.margin(context, _partPadding),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (warning != null)
            Description(warning, color: p.warning)
          else
            const Description(
              "If you lost your recovery code, or someone else may have seen "
              "the code, replace the code. The old code then stops working.",
            ),
          const SizedBox(height: Space.s300),
          OutlinedButton(
            onPressed: () {
              this.setState(() => this.taken = null);
              openReplaceRecoveryCode(context, this.widget.store);
            },
            style: smallOutlined(touchTarget: true),
            child: Text(
              first ? "Make a recovery code" : "Replace recovery code",
            ),
          ),
          if (this.taken == _Taken.yes) ...[
            const SizedBox(height: Space.s300),
            const DoneNote(replacedNote),
          ],
        ],
      ),
    );
  }
}

/// The app's theme on this device: the system's, light or dark.
class _AppearanceSetting extends StatelessWidget {
  const _AppearanceSetting();

  @override
  Widget build(BuildContext context) {
    final appearance = Appearance.of(context);
    return OptionList(
      options: [
        for (final mode in ThemeMode.values) (mode, _appearanceLabel(mode)),
      ],
      value: appearance.value,
      onPick: appearance.choose,
    );
  }
}

/// The key that sends a message on this device.
class _SendKeySetting extends StatelessWidget {
  const _SendKeySetting();

  @override
  Widget build(BuildContext context) {
    final sendKey = SendKey.of(context);
    return OptionList(
      options: [for (final choice in SendWith.values) (choice, choice.label())],
      value: sendKey.value,
      onPick: sendKey.choose,
    );
  }
}

/// How much of the cloud home's files this device keeps, so that they open
/// while it sleeps.
class _FileCacheSetting extends StatelessWidget {
  const _FileCacheSetting({required this.cache, required this.dispatch});

  final rs.FileCache cache;
  final ValueChanged<rs.Intent> dispatch;

  @override
  Widget build(BuildContext context) => OptionList(
    lead:
        "Files you open on Cloud can be kept on this device, so that they "
        "open while Cloud sleeps. Choose how much room they may take.",
    options: const [
      (rs.FileCache.off, "None"),
      (rs.FileCache.mb100, "Up to 100 MB"),
      (rs.FileCache.mb500, "Up to 500 MB"),
      (rs.FileCache.gb1, "Up to 1 GB"),
    ],
    value: this.cache,
    onPick: (size) => this.dispatch(rs.SetFileCacheIntent(size: size)),
    hints: [
      // Nothing is removed while nothing is kept.
      if (this.cache != rs.FileCache.off)
        "When they need more, the files opened longest ago are removed "
            "first.",
    ],
  );
}

/// The account's email: the address with "Change" and "Remove", and a warning
/// while mail to it isn't getting through, or "None" with "Add". Adding or
/// changing it takes a code mailed to the new address, with the password, in
/// a form under the row, which the account's `email_change` drives. Removing
/// it takes the password, in a dialog.
class EmailSetting extends StatefulWidget {
  const EmailSetting({super.key, required this.store, required this.account});

  final ClientStore store;
  final AccountView account;

  @override
  State<EmailSetting> createState() => _EmailSettingState();
}

class _EmailSettingState extends State<EmailSetting> {
  final TextEditingController email = TextEditingController();
  final TextEditingController code = TextEditingController();

  /// The password, emptied as it's sent.
  final TextEditingController password = TextEditingController();
  final FocusNode passwordField = FocusNode();

  /// The form is open: from "Add" or "Change" until the change ends.
  bool editing = false;

  /// The code awaited, with where it went, for `confirming`, which doesn't
  /// say.
  AwaitingCodeEmailChange? sent;

  /// A new code was asked for, and has neither been refused nor sent.
  bool resent = false;

  @override
  void initState() {
    super.initState();
    this.follow(null);
  }

  @override
  void didUpdateWidget(EmailSetting oldWidget) {
    super.didUpdateWidget(oldWidget);
    this.follow(oldWidget.account.emailChange);
  }

  @override
  void dispose() {
    this.email.dispose();
    this.code.dispose();
    this.password.dispose();
    this.passwordField.dispose();
    super.dispose();
  }

  /// Follows the change on from `old`, and announces each new error.
  void follow(EmailChange? old) {
    final change = this.widget.account.emailChange;
    if (change case final AwaitingCodeEmailChange sent) {
      // Another address's code starts afresh.
      if (sent.email != this.sent?.email) this.code.clear();
      this.sent = sent;
      this.editing = true;
    }
    // The code was taken, though no frame may have seen it `confirming`.
    if (change == null &&
        (old is AwaitingCodeEmailChange || old is ConfirmingEmailChange)) {
      this.close();
    }

    final error = _changeError(change);
    if (old != null && error != null && error != _changeError(old)) {
      this.resent = false;
      announce(this.context, error.message);
      // A wrong password puts the cursor back in its field, once enabled.
      if (change is AwaitingCodeEmailChange &&
          error.kind == ErrorKind.badLogin) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (this.mounted) this.passwordField.requestFocus();
        });
      }
    }
  }

  /// Closes the form, forgetting what it held.
  void close() {
    this.editing = false;
    this.sent = null;
    this.resent = false;
    this.email.clear();
    this.code.clear();
    this.password.clear();
  }

  /// Opens the form, clearing a refused removal.
  void open() {
    if (this.widget.account.emailChange is RefusedEmailChange) {
      this.widget.store.dispatch(const rs.CancelEmailChangeIntent());
    }
    this.setState(() => this.editing = true);
  }

  void cancel() {
    if (this.widget.account.emailChange
        case AwaitingCodeEmailChange() || RefusedEmailChange()) {
      this.widget.store.dispatch(const rs.CancelEmailChangeIntent());
    }
    this.setState(this.close);
  }

  void send() {
    final email = this.email.text.trim();
    if (email.isEmpty) return;
    this.widget.store.dispatch(rs.SetEmailIntent(email: email));
  }

  /// Sends the code and the password, emptying the password's field before
  /// anything else can read it.
  void confirm() {
    final password = this.password.text;
    if (this.code.text.trim().isEmpty || password.isEmpty) return;
    this.password.clear();
    this.setState(() => this.resent = false);
    this.widget.store.dispatch(
      rs.ConfirmEmailIntent(code: this.code.text, password: password),
    );
  }

  void resend() {
    this.setState(() {
      this.code.clear();
      this.resent = true;
    });
    this.widget.store.dispatch(const rs.ResendEmailCodeIntent());
    announce(this.context, resentNote);
  }

  Future<void> remove() => showDialog<void>(
    context: this.context,
    builder: (context) => _RemoveEmailDialog(
      store: this.widget.store,
      number: this.widget.account.number,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final account = this.widget.account;
    final current = account.email;
    final change = account.emailChange;
    final busy = switch (change) {
      SendingEmailChange() ||
      ConfirmingEmailChange() ||
      RemovingEmailChange() => true,
      _ => false,
    };

    final actions = switch ((this.editing, busy)) {
      (true, _) => this.form(change),
      (false, true) => const Align(
        alignment: Alignment.centerLeft,
        widthFactor: 1,
        child: Spinner(size: 16),
      ),
      (false, false) => Wrap(
        spacing: Space.s200,
        runSpacing: Space.s200,
        children: [
          OutlinedButton(
            onPressed: this.open,
            style: smallOutlined(touchTarget: true),
            child: Text(current == null ? "Add" : "Change"),
          ),
          if (current != null)
            OutlinedButton(
              onPressed: this.remove,
              style: smallOutlined(touchTarget: true),
              child: const Text("Remove"),
            ),
        ],
      ),
    };
    final refused = account.emailRefused
        ? Description(
            "Mail to this address isn't getting through. Change the "
            "address, or notices and a reset link won't reach you.",
            color: p.warning,
          )
        : null;
    final inset = InCard.margin(
      context,
      const EdgeInsets.symmetric(horizontal: Space.s400),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ListTile(title: AddressText(current ?? "None")),
        if (refused != null)
          Padding(
            padding: inset.copyWith(top: Space.s200),
            child: refused,
          ),
        Padding(
          padding: inset.copyWith(top: Space.s300, bottom: Space.s300),
          child: actions,
        ),
        // Under the actions, which large text would push off the screen.
        if (!this.editing)
          Padding(
            padding: inset.copyWith(bottom: Space.s300),
            child: const Description(
              "An email lets you sign in with your password and a code from "
              "your inbox. We also send security notices and, on request, "
              "a link to reset your account and clear your chats.",
            ),
          ),
      ],
    );
  }

  /// The address to send a code to, or the code that went to it.
  Widget form(EmailChange? change) {
    final store = this.widget.store;
    final sent = switch (change) {
      AwaitingCodeEmailChange() || ConfirmingEmailChange() => this.sent,
      _ => null,
    };
    final codeStep = sent != null;
    final busy =
        change is SendingEmailChange || change is ConfirmingEmailChange;
    final error = _changeError(change);
    // A code's or a password's error shows by its field, an address's by
    // its own, and any other under them.
    String? errorOf(ErrorKind kind) =>
        error?.kind == kind ? error!.message : null;
    final fieldKinds = codeStep
        ? const [ErrorKind.badCode, ErrorKind.badLogin]
        : const [ErrorKind.email];
    final other = fieldKinds.contains(error?.kind) ? null : error?.message;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          this.widget.account.email == null
              ? "Add an email"
              : "Change your email",
          style: Fonts.fontUI.copyWith(
            fontVariations: [InCard.labelWeight(this.context)],
          ),
        ),
        const SizedBox(height: Space.s300),
        if (sent != null) ...[
          Text(
            "Enter the code we sent to ${sent.email}. The code works for 10 "
            "minutes.",
            style: Fonts.fontUI.copyWith(
              color: LxPalette.of(this.context).foreground,
              height: 1.35,
            ),
          ),
          const SizedBox(height: Space.s300),
          MailedCodeField(
            controller: this.code,
            enabled: !busy,
            errorText: errorOf(ErrorKind.badCode),
            onSubmitted: this.confirm,
          ),
          if (this.resent) ...[
            const SizedBox(height: Space.s300),
            const DoneNote(resentNote),
          ],
          if (sent.mailKept) ...[
            const SizedBox(height: Space.s300),
            FakeMailNote(server: store.server, email: sent.email),
          ],
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton(
              onPressed: busy ? null : this.resend,
              style: TextButton.styleFrom(visualDensity: VisualDensity.compact),
              child: const Text("Send a new code"),
            ),
          ),
          PasswordField(
            controller: this.password,
            focusNode: this.passwordField,
            label: "Password",
            enabled: !busy,
            errorText: errorOf(ErrorKind.badLogin),
            onSubmitted: this.confirm,
          ),
        ] else
          TextField(
            controller: this.email,
            autofocus: true,
            enabled: !busy,
            keyboardType: TextInputType.emailAddress,
            autofillHints: const [AutofillHints.email],
            autocorrect: false,
            textInputAction: TextInputAction.done,
            onSubmitted: (_) => this.send(),
            decoration: InputDecoration(
              labelText: "Email",
              errorText: errorOf(ErrorKind.email),
              errorMaxLines: 3,
            ),
          ),
        if (other != null) ...[
          const SizedBox(height: Space.s300),
          ErrorLine(other),
        ],
        const SizedBox(height: Space.s300),
        OverflowBar(
          alignment: MainAxisAlignment.end,
          overflowAlignment: OverflowBarAlignment.end,
          spacing: Space.s200,
          children: [
            TextButton(
              onPressed: busy ? null : this.cancel,
              child: const Text("Cancel"),
            ),
            ListenableBuilder(
              listenable: Listenable.merge([
                this.email,
                this.code,
                this.password,
              ]),
              builder: (context, _) {
                final filled = codeStep
                    ? this.code.text.trim().isNotEmpty &&
                          this.password.text.isNotEmpty
                    : this.email.text.trim().isNotEmpty;
                return FilledButton(
                  onPressed: busy || !filled
                      ? null
                      : codeStep
                      ? this.confirm
                      : this.send,
                  style: FilledButton.styleFrom(
                    minimumSize: const Size(120, 44),
                  ),
                  child: busy
                      ? const Spinner(size: 16)
                      : Text(
                          !codeStep
                              ? "Send code"
                              : this.widget.account.email == null
                              ? "Add email"
                              : "Change email",
                        ),
                );
              },
            ),
          ],
        ),
      ],
    );
  }
}

/// Removes the account's email, with its password. While the core removes
/// it, the field and buttons are off, and it can't be left; it closes once
/// the email is gone. A refusal says why under the field, which is empty and
/// focused again. Leaving clears the refusal.
class _RemoveEmailDialog extends StatefulWidget {
  const _RemoveEmailDialog({required this.store, required this.number});

  final ClientStore store;

  /// The account's number, which signs in once the email is gone.
  final String number;

  @override
  State<_RemoveEmailDialog> createState() => _RemoveEmailDialogState();
}

class _RemoveEmailDialogState extends State<_RemoveEmailDialog> {
  final TextEditingController password = TextEditingController();
  final FocusNode field = FocusNode();

  /// The change as last seen, to tell a new refusal.
  EmailChange? seen;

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

  EmailChange? get change => this.account?.emailChange;

  /// Closes once the email is gone, and focuses the field again on each new
  /// refusal, once it is enabled.
  void onSession() {
    if (this.account?.email == null) {
      // Once only, as the session may change again before it is gone.
      this.widget.store.session.removeListener(this.onSession);
      Navigator.of(this.context).pop();
      return;
    }
    final change = this.change;
    if (change is RefusedEmailChange && change != this.seen) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (this.mounted) this.field.requestFocus();
      });
    }
    this.seen = change;
  }

  /// Sends the password, emptying the field before anything else can read
  /// it.
  void remove() {
    final password = this.password.text;
    this.password.clear();
    this.widget.store.dispatch(rs.RemoveEmailIntent(password: password));
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    // Its groups stay on one line.
    final number = this.widget.number.replaceAll(" ", "\u00a0");
    return ListenableBuilder(
      listenable: Listenable.merge([store.session, this.password]),
      builder: (context, _) {
        final change = this.change;
        final busy = change is RemovingEmailChange;
        final refused = switch (change) {
          RefusedEmailChange(:final error) => error.message,
          _ => null,
        };

        return PopScope(
          canPop: !busy,
          onPopInvokedWithResult: (didPop, _) {
            if (didPop && this.change is RefusedEmailChange) {
              store.dispatch(const rs.CancelEmailChangeIntent());
            }
          },
          child: AppAlertDialog(
            title: const Text("Remove your email?"),
            content: SizedBox(
              width: 380,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    "You'll sign in with your account number, $number, and "
                    "your password. Make sure you have the account number "
                    "saved.",
                    style: Fonts.fontUI.copyWith(
                      color: p.fgSecondary,
                      height: 1.4,
                    ),
                  ),
                  const SizedBox(height: Space.s500),
                  PasswordField(
                    controller: this.password,
                    focusNode: this.field,
                    label: "Password",
                    enabled: !busy,
                    errorText: refused,
                  ),
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: busy ? null : () => Navigator.of(context).pop(),
                child: const Text("Cancel"),
              ),
              FilledButton(
                onPressed: busy || this.password.text.isEmpty
                    ? null
                    : this.remove,
                style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
                child: busy
                    ? const Spinner(size: 16)
                    : const Text("Remove email"),
              ),
            ],
          ),
        );
      },
    );
  }
}

/// Why the last step of an email change failed: a wrong code or password,
/// or a refusal.
ErrorView? _changeError(EmailChange? change) => switch (change) {
  AwaitingCodeEmailChange(:final error) => error,
  RefusedEmailChange(:final error) => error,
  _ => null,
};

/// The model menu's value for its caption, which no model's id is.
const String _captionValue = "";

/// The model menu's value for "Last used", which no model's id is, as none
/// has a space.
const String _lastUsedValue = " last used";

/// The model menu's value for its item that opens the models' prices, which
/// no model's id is, as none has a space.
const String _pricesValue = " prices";

const String _modelTitle = "Model for new chats";

/// The account lock and the defaults for each position of the switch.
class _PrivacySettings extends StatelessWidget {
  const _PrivacySettings({
    required this.store,
    required this.prefs,
    required this.memory,
  });

  final ClientStore store;
  final rs.PrivacyView prefs;
  final bool memory;

  @override
  Widget build(BuildContext context) {
    final prefs = this.prefs;
    final asked = prefs.asked;
    final unlocked = asked.unlockedModel;
    final status = switch (prefs.lastEdit?.outcome) {
      rs.PrivacyEditOutcome.pending => "Saving…",
      rs.PrivacyEditOutcome.changed =>
        "Another device changed this setting first.",
      _ => null,
    };
    void edit(rs.PrivacyChangeView change) =>
        this.store.setPrivacy(prefs, change);
    final margin = InCard.margin(
      context,
      const EdgeInsets.symmetric(horizontal: Space.s400),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s200,
      children: [
        SwitchListTile.adaptive(
          title: const Text("TEE models only"),
          subtitle: const Description(
            "Only send messages to models in secure hardware. You can still "
            "read every chat. Turning this back on can’t undo earlier sharing.",
          ),
          value: asked.teeOnly,
          onChanged: (value) => edit(rs.TeeOnlyPrivacyChangeView(value: value)),
        ),
        this.defaultMenu(
          locked: true,
          model: prefs.lockedModelFixed ? prefs.lockedModel : null,
        ),
        this.defaultMenu(
          locked: false,
          model: unlocked is rs.FixedModelChoiceView ? unlocked.model : null,
        ),
        Padding(
          padding: margin,
          child: Description(
            this.store.modelOptions.free
                ? "Existing chats keep their model. Free keeps your defaults "
                      "for when you have a plan."
                : "Existing chats keep their model.",
          ),
        ),
        SwitchListTile.adaptive(
          title: const Text("Memory access outside a TEE"),
          subtitle: const Description(
            "Let models outside a TEE read and change memory. This requires "
            "memory on and TEE models only off. A chat can still quote "
            "earlier memories.",
          ),
          value: asked.nonTeeMemory,
          onChanged:
              asked.nonTeeMemory || (this.memory && !prefs.inForce.teeOnly)
              ? (value) => edit(rs.NonTeeMemoryPrivacyChangeView(value: value))
              : null,
        ),
        if (status != null)
          Padding(
            padding: margin,
            child: Semantics(liveRegion: true, child: Description(status)),
          ),
        if (!asked.warnOnSwitch)
          Padding(
            padding: margin,
            child: Align(
              alignment: Alignment.centerLeft,
              child: OutlinedButton(
                onPressed: () =>
                    edit(const rs.WarnOnSwitchPrivacyChangeView(value: true)),
                child: const Text("Restore switch confirmations"),
              ),
            ),
          ),
      ],
    );
  }

  /// Draws a default model picker for one state of TEE models only.
  ///
  /// [titleOverride] supplies the Settings row's title for a lone picker.
  /// [lastModel] names the model shown beside Last used, when known.
  Widget defaultMenu({
    required bool locked,
    required String? model,
    String? titleOverride,
    String? lastModel,
  }) {
    final store = this.store;
    final prefs = this.prefs;
    final title =
        titleOverride ??
        (locked ? "When TEE models only is on" : "When TEE models only is off");
    final catalog = store.models.value;
    final models = modelChoices(privacyModels(catalog, locked: locked), model);
    final available = models.any((m) => m.id == model);
    final disabled = store.modelOptions.free || store.readCredit == null;

    void pick(String? value) {
      if (value == null ||
          store.privacyControls != prefs ||
          store.models.value != catalog ||
          store.modelOptions.free ||
          store.readCredit == null) {
        return;
      }
      final id = value == _lastUsedValue ? null : value;
      if (id != null && !models.any((m) => m.id == id)) return;
      if (locked) {
        store.setSettings(model: id, modelFixed: id != null);
      } else {
        store.setPrivacy(
          prefs,
          rs.UnlockedModelPrivacyChangeView(
            value: unlockedChoice(prefs.asked.unlockedModel, id),
          ),
        );
      }
    }

    final direct = models.where((m) => m.level == rs.PrivacyLevelView.zdr);
    final items = <DropdownMenuItem<String>>[
      DropdownMenuItem(
        value: _lastUsedValue,
        child: Text(lastModel == null ? "Last used" : "Last used · $lastModel"),
      ),
      if (model != null && !available)
        DropdownMenuItem(
          value: model,
          enabled: false,
          child: const Text("Unavailable model"),
        ),
      for (final level in [rs.PrivacyLevelView.tee, rs.PrivacyLevelView.zdr])
        if (models.any((m) => m.level == level)) ...[
          DropdownMenuItem(
            enabled: false,
            child: PickCaption(
              level == rs.PrivacyLevelView.tee ? "TEE" : "Outside a TEE",
            ),
          ),
          for (final m in models)
            if (m.level == level)
              DropdownMenuItem(
                value: m.id,
                child: ModelChoice(model: m),
              ),
        ],
      if (direct.isNotEmpty)
        const DropdownMenuItem(
          enabled: false,
          child: PickCaption(_outsideTeeReaders),
        ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (titleOverride == null) PartHeading(title),
        _MenuField(
          menu: MergeSemantics(
            child: Semantics(
              label: title,
              child: DropdownButton<String>(
                key: ValueKey((prefs, locked, disabled, catalog)),
                isExpanded: true,
                itemHeight: null,
                underline: const SizedBox.shrink(),
                value: model ?? _lastUsedValue,
                onChanged: disabled ? null : pick,
                items: items,
                selectedItemBuilder: (_) => [
                  for (final item in items)
                    switch (item.child) {
                      ModelChoice(:final model) => Text(model.name),
                      PickCaption() => const SizedBox.shrink(),
                      final child => child,
                    },
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}

/// The model that new chats run on: a menu, where a model's long name fits.
class _ModelSetting extends StatelessWidget {
  const _ModelSetting({
    required this.store,
    required this.settings,
    this.lastModel,
  });

  final ClientStore store;
  final SettingsView settings;

  /// The model name shown alongside Last used, when known.
  final String? lastModel;

  @override
  Widget build(BuildContext context) {
    final store = this.store;
    final settings = this.settings;
    final models = store.models.value;
    final model = store.defaultModel;
    final free = store.modelOptions.free;
    // The rows under "Last used". The closed menu shows the chosen row's name
    // alone.
    final choices = modelChoices(models, model);
    // "Last used" until the user fixes a model, then the model new chats run
    // on, as on the web. With none, the closed menu is blank.
    final chosen = settings.modelFixed ? model : _lastUsedValue;
    // "Last used"'s row, and its name on the closed menu.
    const lastUsed = Text("Last used");
    final lastModel = this.lastModel;
    // One node, which a screen reader calls by the title.
    final menu = MergeSemantics(
      child: Semantics(
        label: _modelTitle,
        child: DropdownButton<String>(
          value: chosen,
          isExpanded: true,
          // As tall as the caption needs.
          itemHeight: null,
          underline: const SizedBox.shrink(),
          onChanged: (value) {
            if (value == _pricesValue) {
              openModelPrices(context, models);
              return;
            }
            // The plan may have lapsed with the dropdown open.
            final now = store.modelOptions;
            if (free || now.free || value == null) return;
            if (value == _lastUsedValue) {
              store.setSettings(modelFixed: false);
            } else if (now.offers(value, store.defaultModel)) {
              store.setSettings(model: value, modelFixed: true);
            }
          },
          selectedItemBuilder: (context) => [
            const SizedBox.shrink(),
            lastUsed,
            for (final choice in choices) Text(choice.name),
            if (hasPrices(models)) const SizedBox.shrink(),
          ],
          items: [
            // A rule under the caption, and over the prices' item.
            const DropdownMenuItem(
              value: _captionValue,
              enabled: false,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  SizedBox(height: Space.s200),
                  PickCaption(modelsCaption),
                  SizedBox(height: Space.s300),
                  Divider(),
                ],
              ),
            ),
            DropdownMenuItem(
              value: _lastUsedValue,
              enabled: !free,
              child: lastModel == null
                  ? lastUsed
                  : Text("Last used · $lastModel"),
            ),
            for (final choice in choices)
              DropdownMenuItem(
                value: choice.id,
                enabled: !free,
                child: ModelChoice(model: choice),
              ),
            if (hasPrices(models))
              DropdownMenuItem(
                value: _pricesValue,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    const Divider(),
                    // The rule at the item's top, as tall as the
                    // others.
                    ConstrainedBox(
                      constraints: const BoxConstraints(
                        minHeight: kMinInteractiveDimension - 1,
                      ),
                      child: const Row(
                        children: [
                          Icon(LxIcons.credits, size: 18),
                          SizedBox(width: Space.s300),
                          Flexible(child: Text(pricesItem)),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
    return _MenuField(menu: menu);
  }
}

/// Places the menu below the detail heading.
class _MenuField extends StatelessWidget {
  const _MenuField({required this.menu});

  final Widget menu;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsetsDirectional.only(end: Space.s200),
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 44),
      child: this.menu,
    ),
  );
}

const String _effortTitle = "Effort for new chats";

/// A choice in the effort's menu: "Last used", or a level, none for the
/// model's default.
typedef _EffortChoice = ({bool lastUsed, String? level});

/// The reasoning effort that new chats start with: a menu, as the model's.
/// "Last used" until the user fixes a level, then that level, and "Default"
/// for one that the model lacks.
///
/// While it waits, it can't be opened, and a loading circle takes its
/// arrow's place. It keeps its size and the focus, and names no choice
/// until the settings are read.
class _EffortSetting extends StatefulWidget {
  const _EffortSetting({
    required this.settings,
    required this.efforts,
    required this.waits,
    required this.dispatch,
  });

  final SettingsView settings;

  /// The levels of the model that new chats run on.
  final List<String> efforts;

  /// What the menu waits on, if it waits.
  final PickWaits? waits;
  final void Function(rs.Intent) dispatch;

  @override
  State<_EffortSetting> createState() => _EffortSettingState();
}

class _EffortSettingState extends State<_EffortSetting> {
  static const _EffortChoice _lastUsed = (lastUsed: true, level: null);
  final MenuController menu = MenuController();
  final FocusNode focus = FocusNode();
  EdgeInsets reserved = const EdgeInsets.all(Space.s200);

  @override
  void dispose() {
    this.focus.dispose();
    super.dispose();
  }

  void toggle(BuildContext field) {
    if (this.widget.waits != null) return;
    if (this.menu.isOpen) {
      this.menu.close();
      return;
    }
    final overlay = Overlay.of(field).context;
    final box = field.findRenderObject()! as RenderBox;
    final bottom = box
        .localToGlobal(
          box.size.bottomLeft(Offset.zero),
          ancestor: overlay.findRenderObject(),
        )
        .dy;
    final view = MediaQuery.of(overlay);
    this.setState(() {
      this.reserved = EdgeInsets.fromLTRB(
        Space.s200,
        bottom,
        Space.s200,
        view.padding.bottom + view.viewInsets.bottom + Space.s200,
      );
    });
    this.menu.open();
  }

  void pick(_EffortChoice choice) {
    if (this.widget.waits != null) return;
    this.widget.dispatch(
      choice.lastUsed
          ? const rs.UnfixNewChatEffortIntent()
          : rs.FixNewChatEffortIntent(effort: choice.level),
    );
  }

  @override
  Widget build(BuildContext context) {
    final settings = this.widget.settings;
    final waits = this.widget.waits;
    final level = this.widget.efforts.contains(settings.effort)
        ? settings.effort
        : null;
    final chosen = settings.effortFixed
        ? (lastUsed: false, level: level)
        : _lastUsed;
    final names = <_EffortChoice, String>{
      _lastUsed: "Last used",
      for (final level in [null, ...this.widget.efforts])
        (lastUsed: false, level: level): EffortPicker.nameOf(level),
    };
    return LayoutBuilder(
      builder: (context, constraints) => MenuAnchor(
        controller: this.menu,
        childFocusNode: this.focus,
        reservedPadding: this.reserved,
        crossAxisUnconstrained: false,
        style: MenuStyle(
          alignment: AlignmentDirectional.bottomStart,
          minimumSize: WidgetStatePropertyAll(Size(constraints.maxWidth, 0)),
        ),
        menuChildren: [
          for (final entry in names.entries)
            PickRow(
              checked: entry.key == chosen,
              onPick: () => this.pick(entry.key),
              child: Text(entry.value),
            ),
        ],
        builder: (field, _, _) => MergeSemantics(
          child: Semantics(
            label: _effortTitle,
            button: true,
            onTap: waits == null ? () => this.toggle(field) : null,
            child: InkWell(
              focusNode: this.focus,
              onTap: () => this.toggle(field),
              excludeFromSemantics: true,
              child: ConstrainedBox(
                constraints: const BoxConstraints(minHeight: 44),
                child: Row(
                  children: [
                    Expanded(
                      child: Opacity(
                        opacity: waits == PickWaits.unnamed ? 0 : 1,
                        child: Text(names[chosen]!),
                      ),
                    ),
                    SizedBox.square(
                      dimension: 24,
                      child: waits == null
                          ? const Icon(Icons.arrow_drop_down, size: 24)
                          : const Center(child: Spinner(label: "Loading")),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Which calls wait for approval, and whether mail and invites do.
class _ApprovalSettings extends StatelessWidget {
  const _ApprovalSettings({
    required this.store,
    required this.settings,
    required this.asking,
    required this.item,
  });

  final ClientStore store;
  final SettingsView settings;

  /// The option group to show when opened by a specific Settings row.
  final rs.SettingsItem item;

  /// As [stillAsking] says.
  final List<String> asking;

  @override
  Widget build(BuildContext context) {
    final store = this.store;
    final settings = this.settings;
    final send = settings.send;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // Before the agent changes things, it asks or goes ahead, but a
        // machine home without a sandbox still asks for some tools.
        if (this.item is rs.ApprovalSettingsItem) ...[
          OptionList(
            options: const [
              (ApprovalMode.ask, "Ask me first"),
              (ApprovalMode.auto, "Go ahead without asking"),
            ],
            value: settings.mode,
            onPick: (mode) => store.setSettings(mode: mode),
            hints: settings.mode == ApprovalMode.auto ? this.asking : const [],
          ),
        ],
        if (this.item is rs.SendingSettingsItem) ...[
          // A mail sent can't be taken back, so going ahead asks first.
          OptionList(
            options: const [
              (SendMode.ask, "Ask me first"),
              (SendMode.auto, "Go ahead without asking"),
            ],
            value: send.mode,
            onPick: (mode) async {
              if (mode == SendMode.auto) {
                final confirm = send.confirm;
                final sure = await confirmForGood(
                  context,
                  title: confirm.title,
                  body: confirm.body,
                  action: confirm.action,
                );
                if (!sure) return;
              }
              store.setSettings(send: mode);
            },
            hints: [send.detail],
          ),
        ],
      ],
    );
  }
}

/// Chooses whether new chats start with the home's memory.
class _MemorySwitch extends StatelessWidget {
  const _MemorySwitch({required this.store, required this.settings});

  final ClientStore store;
  final SettingsView settings;

  @override
  Widget build(BuildContext context) {
    const title = "Remember across chats";
    const description =
        "When this setting is off, new chats start without the "
        "memory, and your agent adds nothing to the memory. The "
        "memory stays until you clear it.";
    const label = Text(title, style: Fonts.fontUI);
    const detail = Description(description);
    final value = this.settings.memory;
    void change(bool memory) => this.store.setSettings(memory: memory);
    return LayoutBuilder(
      builder: (context, constraints) {
        final titleWidth = textWidths(context, title, style: Fonts.fontUI).word;
        final detailWidth = textWidths(
          context,
          description,
          style: hintStyle(context),
        ).word;
        // Leave room for either platform's switch and the tile's title gap.
        final textRoom = constraints.maxWidth - 80;
        if (titleWidth <= textRoom && detailWidth <= textRoom) {
          return SwitchListTile.adaptive(
            title: label,
            subtitle: detail,
            value: value,
            onChanged: change,
          );
        }
        return MergeSemantics(
          child: InkWell(
            onTap: () => change(!value),
            canRequestFocus: false,
            excludeFromSemantics: true,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                label,
                detail,
                Switch.adaptive(value: value, onChanged: change),
              ],
            ),
          ),
        );
      },
    );
  }
}

/// The lines under "While you're away", which say no more and no less than
/// the copies of the cloud home's key with lexe.cloud's key service let
/// lexe.cloud do: the copy on the key host offered now, then each earlier
/// one, which nobody can withdraw. None while there is nothing to say. A
/// line that asks for a wake names the button labelled `wake`, if one is
/// offered.
List<String> depositLines(
  SettingsView settings, {
  String? wake,
  DateTime? now,
}) {
  String date(int expiresAt) =>
      date_format.formatDay(expiresAt * 1000, now: now);
  final current = _depositLine(settings.deposit, wake, date);
  return [
    ?current,
    for (final copy in settings.earlierDeposits)
      "An earlier copy of Cloud's key stays with lexe.cloud until "
          "${date(copy.expiresAt)}. That copy can't be withdrawn.",
  ];
}

/// The wake the lines offer while the cloud home needs to wake once from
/// this device: the one its tile offers, with the tile's label.
({HomeView home, String label})? _depositWake(
  SettingsView settings,
  List<HomeView> homes,
  CreditsView? credits,
) {
  if (settings.deposit case NotKeptDepositView(
    reason: NeverOpenedNotKeptReason(),
  )) {
    final home = homes.where((home) => home.kind == HomeKind.cloud).firstOrNull;
    if (home == null) return null;
    final label = offeredWake(home, credits);
    return label == null ? null : (home: home, label: label);
  }
  return null;
}

/// The line for the copy on the key host offered now, and the label of the
/// `wake` offered, if any; `date` says a copy's expiry.
String? _depositLine(
  DepositView deposit,
  String? wake,
  String Function(int expiresAt) date,
) => switch (deposit) {
  NoCloudHomeDepositView() || CheckingDepositView() => null,
  KeptDepositView(:final expiresAt) =>
    "lexe.cloud holds Cloud's key until ${date(expiresAt)}, and can start "
        "Cloud for a routine while your devices are off.",
  WorkingDepositView() => "Giving Cloud's key to lexe.cloud…",
  NotKeptDepositView(:final reason) => switch (reason) {
    NeverOpenedNotKeptReason() =>
      "Routines can't start Cloud until Cloud wakes once from this device. "
          "To wake Cloud, send Cloud a message"
          "${wake == null ? "" : ", or press $wake"}.",
    FailedNotKeptReason(:final error) =>
      "Couldn't give Cloud's key to lexe.cloud. Reason: ${error.message}",
    WaitingNotKeptReason() =>
      "So that routines can start Cloud while your devices are off, this "
          "device gives Cloud's key to lexe.cloud, the service that runs "
          "Cloud, the next time this device reaches Cloud.",
  },
};

/// The line under a machine home's row: in force, its sandbox walls off the
/// agent's programs there; off, the tools that run programs ask every time,
/// whatever the mode. None for the cloud home, or a machine home that hasn't
/// said or says what this version doesn't know.
String? sandboxLine(HomeView home) {
  final runs = "On ${home.name}, the agent runs programs";
  return switch (home.sandbox) {
    InForceSandboxView() => "$runs in a sandbox.",
    OffSandboxView(:final why, :final asks) when asks.isEmpty =>
      "$runs without a sandbox. Reason: ${sentence(why.trim())}",
    OffSandboxView(:final why, :final asks) =>
      "$runs without a sandbox, so it asks before each use of "
          "${listed(asks)}. Reason: ${sentence(why.trim())}",
    _ => null,
  };
}

/// Under "Go ahead without asking", while it is chosen: a line for each
/// machine home whose sandbox is off, where its tools still ask.
List<String> stillAsking(List<HomeView> homes) => [
  for (final home in homes)
    if (home.sandbox case OffSandboxView(:final asks) when asks.isNotEmpty)
      "On ${home.name}, the agent runs programs without a sandbox, so it "
          "still asks before each use of ${listed(asks)}.",
];

/// Changes the password: "Change password" opens a form for the current
/// one, a new one with the core's verdict, typed again, and how the change
/// went. Once changed, the form closes, saying so beside its button.
class ChangePasswordForm extends StatefulWidget {
  const ChangePasswordForm({
    super.key,
    required this.store,
    required this.changing,
  });

  final ClientStore store;

  /// A change is under way.
  final bool changing;

  @override
  State<ChangePasswordForm> createState() => _ChangePasswordFormState();
}

class _ChangePasswordFormState extends State<ChangePasswordForm> {
  final TextEditingController current = TextEditingController();
  final TextEditingController password = TextEditingController();
  final TextEditingController confirm = TextEditingController();
  late final StreamSubscription<PasswordChangedUpdate> outcomes;
  bool passwordOk = false;

  /// The form is open: from "Change password" until it changes or is
  /// cancelled.
  bool open = false;

  /// A change was asked for, so the confirmation says if it differs.
  bool checked = false;

  /// How the last change asked for here ended: none while there is none.
  PasswordChangedUpdate? outcome;

  @override
  void initState() {
    super.initState();
    this.outcomes = this.widget.store.passwordChanged.listen((outcome) {
      this.setState(() {
        this.outcome = outcome;
        if (outcome.error == null) this.close();
      });
    });
  }

  /// Closes the form, empty.
  void close() {
    this.open = false;
    this.current.clear();
    this.password.clear();
    this.confirm.clear();
    this.checked = false;
  }

  @override
  void dispose() {
    this.outcomes.cancel().ignore();
    this.current.dispose();
    this.password.dispose();
    this.confirm.dispose();
    super.dispose();
  }

  void submit() {
    if (!this.passwordOk || this.current.text.isEmpty) return;
    this.setState(() {
      this.outcome = null;
      this.checked = true;
    });
    if (this.confirm.text != this.password.text) return;
    this.widget.store.dispatch(
      rs.ChangePasswordIntent(
        current: this.current.text,
        password: this.password.text,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final changing = this.widget.changing;
    if (!this.open) {
      return Wrap(
        spacing: Space.s300,
        runSpacing: Space.s200,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          OutlinedButton(
            onPressed: () => this.setState(() {
              this.open = true;
              this.outcome = null;
            }),
            style: smallOutlined(touchTarget: true),
            child: const Text("Change password"),
          ),
          if (this.outcome case PasswordChangedUpdate(error: null))
            const _PasswordChanged(),
        ],
      );
    }
    return AutofillGroup(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Description(
            "Your password encrypts your account. Changing your password "
            "signs out your other devices, but your recovery code stays the "
            "same and your agent keeps running.",
          ),
          const SizedBox(height: Space.s300),
          PasswordField(
            controller: this.current,
            label: "Current password",
            autofocus: true,
          ),
          const SizedBox(height: Space.s300),
          PasswordField(
            controller: this.password,
            label: "New password",
            newPassword: true,
            onSubmitted: this.submit,
            scrollPadding: PasswordVerdict.fieldScrollPadding,
          ),
          const SizedBox(height: Space.s300),
          PasswordVerdict(
            password: this.password,
            onVerdict: (ok) => this.setState(() => this.passwordOk = ok),
          ),
          const SizedBox(height: Space.s300),
          ListenableBuilder(
            listenable: Listenable.merge([this.password, this.confirm]),
            builder: (context, _) => PasswordField(
              controller: this.confirm,
              label: "Confirm new password",
              newPassword: true,
              errorText: this.checked && this.confirm.text != this.password.text
                  ? "The passwords don't match."
                  : null,
              onSubmitted: this.submit,
            ),
          ),
          const SizedBox(height: Space.s400),
          Row(
            children: [
              Expanded(
                child: switch (this.outcome) {
                  _ when changing => const SizedBox.shrink(),
                  PasswordChangedUpdate(:final error?) => ErrorMessageSection(
                    ErrorMessage(
                      title: "Couldn't change the password",
                      message: error.message,
                    ),
                  ),
                  _ => const SizedBox.shrink(),
                },
              ),
              const SizedBox(width: Space.s300),
              TextButton(
                onPressed: changing
                    ? null
                    : () => this.setState(() {
                        this.close();
                        this.outcome = null;
                      }),
                child: const Text("Cancel"),
              ),
              const SizedBox(width: Space.s200),
              FilledButton(
                onPressed: this.passwordOk && !changing ? this.submit : null,
                style: FilledButton.styleFrom(minimumSize: const Size(160, 44)),
                child: changing
                    ? const Spinner(size: 16)
                    : const Text("Change password"),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

/// "Password changed", beside the button that opens the form again.
class _PasswordChanged extends StatelessWidget {
  const _PasswordChanged();

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Icon(LxIcons.done, size: 18, color: p.success, fill: 1),
        const SizedBox(width: Space.s200),
        Text(
          "Password changed",
          style: Fonts.fontUI.copyWith(
            color: p.success,
            fontSize: Fonts.size200,
          ),
        ),
      ],
    );
  }
}
