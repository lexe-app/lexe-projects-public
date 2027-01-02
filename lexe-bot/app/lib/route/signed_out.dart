// Before the account is ready: sign up, sign in, recover, the new account's
// recovery code, the agreement that a platform may ask for before its first
// use on a device, and unlocking. Also the notices that stand in for the app,
// as when it must be updated.

import 'dart:async' show unawaited;
import 'dart:math' show min;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AwaitingCodeSessionView,
        CodeTask,
        ErrorKind,
        ErrorView,
        KeptDepositView,
        ReadySessionView,
        SessionStep,
        SessionTask,
        SessionView,
        SettingsView,
        SignedOutSessionView,
        SignupPolicy,
        WorkingSessionView;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/gestures.dart' show TapGestureRecognizer;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show TextInputFormatter;
import 'package:lexe_bot/cfg.dart' as cfg;
import 'package:lexe_bot/connections.dart' show privacyPolicy, terms;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/updater.dart'
    show
        CarriedDrafts,
        UpToDate,
        UpdateChecking,
        UpdateDownloading,
        UpdateFailed,
        UpdateIdle,
        UpdateReady,
        Updater;
import 'package:lexe_bot/widget/components.dart'
    show
        AccountNumber,
        AppAlertDialog,
        DoneNote,
        ErrorMessage,
        ErrorMessageSection,
        HeadingText,
        LxFilledButton,
        LxLogo,
        PasswordField,
        PasswordVerdict,
        ScrollableSinglePageBody,
        Spinner,
        SubheadingText,
        announce,
        bareAccountNumber,
        confirmForGood,
        copyText,
        isDesktop,
        spacedGroups;
import 'package:lexe_bot/widget/mailed_code.dart'
    show FakeMailNote, MailedCodeField, resentNote;
import 'package:lexe_bot/widget/markdown.dart' show openLink;

/// A page of the signed-out flow: its fields, and its buttons at the bottom,
/// full width, one above the other.
class _FormPage extends StatelessWidget {
  const _FormPage({this.onBack, required this.body, this.buttons = const []});

  final VoidCallback? onBack;
  final List<Widget> body;
  final List<Widget> buttons;

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      automaticallyImplyLeading: false,
      leading: this.onBack == null
          ? null
          : IconButton(
              tooltip: "Back",
              onPressed: this.onBack,
              icon: Icon(LxIcons.back),
            ),
    ),
    body: AutofillGroup(
      child: ScrollableSinglePageBody(
        // The page can scroll to an error only if the error is built.
        lazy: false,
        body: this.body,
        bottom: this.buttons.isEmpty
            ? null
            : Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: this.buttons,
              ),
      ),
    ),
  );
}

/// Which form the signed-out flow shows.
enum _Form { landing, signUp, signUpNoEmail, signIn, recover, reset, waitlist }

/// Signed out, or signing up, in or recovering: the forms, the screen for a
/// mailed code, and the client's steps. The forms keep what was typed while
/// the client works, and the code screen stays up while it checks the code.
class SignedOutFlow extends StatefulWidget {
  const SignedOutFlow({super.key, required this.store, required this.session});

  final ClientStore store;

  /// `signed_out`, `awaiting_code`, or `working` on a task but `unlock`.
  final SessionView session;

  @override
  State<SignedOutFlow> createState() => _SignedOutFlowState();
}

class _SignedOutFlowState extends State<SignedOutFlow> {
  _Form form = _Form.landing;

  /// Signing in's email or account number.
  final _NameController name = _NameController();
  final TextEditingController password = TextEditingController();
  final TextEditingController confirm = TextEditingController();
  final TextEditingController email = TextEditingController();
  final TextEditingController recoveryCode = TextEditingController();
  final TextEditingController mailedCode = TextEditingController();
  final TextEditingController invite = TextEditingController();
  bool passwordOk = false;

  /// A form was sent, so its own checks show.
  bool checked = false;

  /// The error was shown for an earlier attempt, and the user has moved on.
  ErrorView? dismissed;

  // The places in the forms that show an error. Each field keeps its key with
  // an error or without, as a field whose key changes loses its focus.
  final GlobalKey noticePlace = GlobalKey();
  final GlobalKey emailPlace = GlobalKey();
  final GlobalKey namePlace = GlobalKey();
  final GlobalKey recoveryCodePlace = GlobalKey();
  final GlobalKey newPasswordPlace = GlobalKey();
  final GlobalKey invitePlace = GlobalKey();
  final GlobalKey otherErrorPlace = GlobalKey();

  /// The code the session awaits, kept through the `working` that checks it.
  AwaitingCodeSessionView? awaiting;

  /// A new code was asked for, and has neither failed nor been entered.
  bool resent = false;

  /// Whether signing up needs an invite, once lexe.bot says. Until then, or
  /// if it can't, the sign-up shows as it did before lexe.bot could say.
  SignupPolicy? policy;

  /// A sign-up was refused for its invite. A server whose policy is unknown
  /// may refuse one, and the form then asks for an invite until it is left.
  bool inviteRefused = false;

  @override
  void initState() {
    super.initState();
    this.follow(null);
    unawaited(this.askPolicy());
  }

  Future<void> askPolicy() async {
    final policy = await this.widget.store.signupPolicy();
    if (this.mounted) this.setState(() => this.policy = policy);
  }

  @override
  void didUpdateWidget(SignedOutFlow oldWidget) {
    super.didUpdateWidget(oldWidget);
    this.follow(oldWidget.session);
  }

  @override
  void dispose() {
    this.name.dispose();
    this.password.dispose();
    this.confirm.dispose();
    this.email.dispose();
    this.recoveryCode.dispose();
    this.mailedCode.dispose();
    this.invite.dispose();
    super.dispose();
  }

  /// Follows the session on from `old`: keeps the code screen from
  /// `awaiting_code` until `signed_out`, opens the sign-in form on news that
  /// the account was reset, and announces each new error.
  void follow(SessionView? old) {
    final session = this.widget.session;
    if (session is AwaitingCodeSessionView) {
      // The form to go back to, with the address, even when the app opens
      // on a code that an earlier run asked for.
      if (this.awaiting == null) {
        final (form, field) = switch (session.task) {
          CodeTask.signUp => (_Form.signUp, this.email),
          CodeTask.signIn => (_Form.signIn, this.name),
        };
        this.form = form;
        if (field.text.isEmpty) field.text = session.email;
      }
      this.awaiting = session;
    }
    if (session is SignedOutSessionView) {
      this.awaiting = null;
      this.mailedCode.clear();
      this.resent = false;
    }

    final error = _sessionError(session);
    final isNew = error != null && error != _sessionError(old);
    if (isNew && _signInNotices.contains(error.kind)) {
      this.form = _Form.signIn;
    }
    if (isNew && error.kind == ErrorKind.invite) this.inviteRefused = true;
    if (old != null && isNew) {
      this.resent = false;
      announce(this.context, error.message);
      // A small phone shows a part of the form at a time, which may not be
      // the error's.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (this.placeOf(error.kind).currentContext case final place?) {
          unawaited(Scrollable.ensureVisible(place, alignment: 0.5));
          // A place taller than the view shows its end, where a field has its
          // error, but a notice shows its start.
          unawaited(
            Scrollable.ensureVisible(
              place,
              alignmentPolicy: _signInNotices.contains(error.kind)
                  ? ScrollPositionAlignmentPolicy.keepVisibleAtStart
                  : ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
            ),
          );
        }
      });
    }
  }

  /// Where a form shows an error of `kind`.
  GlobalKey placeOf(ErrorKind kind) => switch (kind) {
    _ when _signInNotices.contains(kind) => this.noticePlace,
    ErrorKind.email => this.emailPlace,
    ErrorKind.accountNumber => this.namePlace,
    ErrorKind.recoveryCode => this.recoveryCodePlace,
    ErrorKind.password => this.newPasswordPlace,
    ErrorKind.invite => this.invitePlace,
    _ => this.otherErrorPlace,
  };

  void show(_Form form) => this.setState(() {
    this.form = form;
    this.password.clear();
    this.confirm.clear();
    this.passwordOk = false;
    this.checked = false;
    this.inviteRefused = false;
    this.dismissed = _sessionError(this.widget.session);
  });

  /// Switches between signing up with an email and without, keeping what
  /// was typed.
  void showSignUp(_Form form) => this.setState(() {
    this.form = form;
    this.checked = false;
  });

  void submit() {
    this.setState(() => this.checked = true);
    final passwordsOk =
        this.passwordOk && this.confirm.text == this.password.text;
    final invite = this.invite.text.trim();
    // A password manager saves the name as its field holds it.
    for (final name in [this.name, this.email]) {
      final trimmed = name.text.trim();
      if (trimmed != name.text) name.text = trimmed;
    }

    final intent = switch (this.form) {
      _Form.landing || _Form.reset || _Form.waitlist => null,
      _Form.signUp ||
      _Form.signUpNoEmail ||
      _Form.recover when !passwordsOk => null,
      _Form.signUp || _Form.signUpNoEmail => rs.SignUpIntent(
        password: this.password.text,
        email: this.form == _Form.signUp ? this.email.text : null,
        invite: invite.isEmpty ? null : invite,
      ),
      _Form.signIn => rs.SignInIntent(
        name: this.name.text,
        password: this.password.text,
      ),
      _Form.recover => rs.RecoverIntent(
        code: this.recoveryCode.text,
        password: this.password.text,
      ),
    };
    if (intent == null) return;
    this.dismissed = null;
    this.widget.store.dispatch(intent);
  }

  void enterCode() {
    if (this.mailedCode.text.trim().isEmpty) return;
    this.setState(() {
      this.dismissed = null;
      this.resent = false;
    });
    this.widget.store.dispatch(rs.EnterCodeIntent(code: this.mailedCode.text));
  }

  void resendCode() {
    this.setState(() {
      this.mailedCode.clear();
      this.resent = true;
    });
    this.widget.store.dispatch(const rs.ResendCodeIntent());
    announce(this.context, resentNote);
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final session = this.widget.session;
    final working = session is WorkingSessionView ? session : null;
    final error = identical(_sessionError(session), this.dismissed)
        ? null
        : _sessionError(session);

    if (this.awaiting case final awaiting?) {
      return _CodePage(
        store: store,
        awaiting: awaiting,
        code: this.mailedCode,
        working: working,
        error: error,
        resent: this.resent,
        onEnter: this.enterCode,
        onResend: this.resendCode,
        onCancel: () => store.dispatch(const rs.CancelCodeIntent()),
      );
    }
    if (working != null) return WorkingPage(working: working);

    /// The error, if it is of `kind`, for its field.
    String? errorOf(ErrorKind kind) =>
        error?.kind == kind ? error!.message : null;

    /// The error, unless a field of the form shows it, or a field the form
    /// lacks would.
    String? otherError(Set<ErrorKind> fields) =>
        error == null || fields.contains(error.kind) ? null : error.message;

    /// [otherError] under `title`.
    Widget otherSection(String title, Set<ErrorKind> fields) =>
        ErrorMessageSection(switch (otherError(fields)) {
          final message? => ErrorMessage(title: title, message: message),
          null => null,
        }, key: this.otherErrorPlace);

    // A phone's keyboard could cover the error.
    final focusFirst = isDesktop || error == null;

    final passwordError = errorOf(ErrorKind.password);
    final mismatch = this.checked && this.confirm.text != this.password.text
        ? "The passwords don't match."
        : null;
    final inviteError = errorOf(ErrorKind.invite);
    final inviteOnly = this.policy == SignupPolicy.inviteOnly;
    final asksInvite = store.asksInvite || inviteOnly || this.inviteRefused;
    void back() => this.show(_Form.landing);

    /// A new password, its verdict, and the same again to confirm it.
    List<Widget> newPassword({required String label, bool autofocus = false}) =>
        [
          PasswordField(
            key: this.newPasswordPlace,
            controller: this.password,
            label: label,
            newPassword: true,
            autofocus: autofocus,
            errorText: passwordError,
            onSubmitted: this.submit,
            scrollPadding: PasswordVerdict.fieldScrollPadding,
          ),
          const SizedBox(height: Space.s300),
          PasswordVerdict(
            password: this.password,
            email: this.form == _Form.signUp ? this.email : null,
            onVerdict: (ok) => this.setState(() => this.passwordOk = ok),
          ),
          const SizedBox(height: Space.s400),
          PasswordField(
            controller: this.confirm,
            label: "Confirm password",
            newPassword: true,
            errorText: mismatch,
            onSubmitted: this.submit,
          ),
        ];

    switch (this.form) {
      case _Form.landing:
        return _Landing(
          onShow: this.show,
          inviteOnly: inviteOnly,
          notice: errorOf(ErrorKind.accountDeleted),
          unfinished: this.signUpUnfinished
              ? _UnfinishedSignUp(
                  onFinish: () => this.show(_Form.signUp),
                  onDiscard: () =>
                      store.dispatch(const rs.DiscardSignUpIntent()),
                )
              : null,
        );
      case _Form.signUp || _Form.signUpNoEmail:
        final withEmail = this.form == _Form.signUp;
        final unfinished = this.signUpUnfinished;
        return _FormPage(
          onBack: back,
          body: [
            const HeadingText(text: "Create your account"),
            SubheadingText(
              text: switch ((unfinished, withEmail)) {
                (true, _) => "Enter the password you signed up with to finish.",
                (false, true) =>
                  "Your password encrypts everything, so choose a strong "
                      "password. Nobody at lexe.bot can read your password "
                      "or recover what the password encrypts.",
                (false, false) =>
                  "You don't need an email or phone number. You'll sign in "
                      "with an account number we give you, and your "
                      "password, which encrypts everything.",
              },
            ),
            const SizedBox(height: Space.s600),
            if (withEmail) ...[
              TextField(
                key: this.emailPlace,
                controller: this.email,
                autofocus: focusFirst,
                keyboardType: TextInputType.emailAddress,
                autofillHints: const [
                  AutofillHints.username,
                  AutofillHints.email,
                ],
                autocorrect: false,
                textInputAction: TextInputAction.next,
                decoration: InputDecoration(
                  labelText: "Email",
                  helperText:
                      "You sign in with this address, and get your receipts "
                      "there.",
                  helperMaxLines: 3,
                  errorText: errorOf(ErrorKind.email),
                  errorMaxLines: 3,
                ),
              ),
              const _LosePassword(),
              const SizedBox(height: Space.s200),
            ],
            ...newPassword(
              label: "Password",
              autofocus: !withEmail && focusFirst,
            ),
            if (asksInvite) ...[
              const SizedBox(height: Space.s400),
              TextField(
                key: this.invitePlace,
                controller: this.invite,
                autocorrect: false,
                enableSuggestions: false,
                decoration: InputDecoration(
                  labelText: "Invite code",
                  helperText: store.asksInvite
                      ? "Staging only: the invite code keeps people outside "
                            "Lexe from making free accounts. Get your code at "
                            "staging.lexe.bot."
                      : "lexe.bot is invite-only for now.",
                  helperMaxLines: 4,
                  errorText: inviteError,
                  errorMaxLines: 3,
                ),
              ),
            ],
            const SizedBox(height: Space.s400),
            otherSection("Couldn't create the account", const {
              ErrorKind.email,
              ErrorKind.password,
              ErrorKind.invite,
            }),
            const SizedBox(height: Space.s600),
          ],
          buttons: [
            LxFilledButton(
              label: Text(switch ((unfinished, withEmail)) {
                (true, _) => "Finish signing up",
                (false, true) => "Continue",
                (false, false) => "Create account",
              }),
              onTap: this.passwordOk ? this.submit : null,
            ),
            const SizedBox(height: Space.s300),
            const _AgreementLine(),
            const SizedBox(height: Space.s300),
            TextButton(
              onPressed: () => this.showSignUp(
                withEmail ? _Form.signUpNoEmail : _Form.signUp,
              ),
              child: Text(
                withEmail
                    ? "Sign up without an email"
                    : "Sign up with an email",
              ),
            ),
          ],
        );
      case _Form.signIn:
        return _FormPage(
          onBack: back,
          body: [
            const HeadingText(text: "Sign in"),
            if (errorOf(ErrorKind.accountReset) ??
                    errorOf(ErrorKind.passwordChanged)
                case final notice?) ...[
              const SizedBox(height: Space.s300),
              _Notice(notice, key: this.noticePlace),
            ],
            const SizedBox(height: Space.s500),
            _NameField(
              key: this.namePlace,
              controller: this.name,
              autofocus: focusFirst,
              errorText: errorOf(ErrorKind.accountNumber),
            ),
            const SizedBox(height: Space.s400),
            PasswordField(
              controller: this.password,
              label: "Password",
              errorText: passwordError,
              onSubmitted: this.submit,
            ),
            const SizedBox(height: Space.s400),
            otherSection("Couldn't sign in", const {
              ErrorKind.accountNumber,
              ErrorKind.password,
              ..._signInNotices,
            }),
            const SizedBox(height: Space.s600),
          ],
          buttons: [
            LxFilledButton(label: const Text("Sign in"), onTap: this.submit),
            const SizedBox(height: Space.s300),
            TextButton(
              onPressed: () => this.show(_Form.recover),
              child: const Text("Forgot your password?"),
            ),
          ],
        );
      case _Form.recover:
        return _FormPage(
          onBack: back,
          body: [
            const HeadingText(text: "Recover your account"),
            const SubheadingText(
              text: "Your recovery code lets you set a new password.",
            ),
            const SizedBox(height: Space.s600),
            TextField(
              key: this.recoveryCodePlace,
              controller: this.recoveryCode,
              autofocus: focusFirst,
              autocorrect: false,
              enableSuggestions: false,
              textCapitalization: TextCapitalization.characters,
              minLines: 1,
              maxLines: 3,
              style: Fonts.fontMono.copyWith(fontSize: Fonts.size300),
              decoration: InputDecoration(
                labelText: "Recovery code",
                errorText: errorOf(ErrorKind.recoveryCode),
                // An old code's reason takes the most.
                errorMaxLines: 4,
              ),
            ),
            const SizedBox(height: Space.s400),
            ...newPassword(label: "New password"),
            const SizedBox(height: Space.s400),
            otherSection("Couldn't recover the account", const {
              ErrorKind.recoveryCode,
              ErrorKind.password,
            }),
            const SizedBox(height: Space.s600),
          ],
          buttons: [
            LxFilledButton(
              label: const Text("Recover account"),
              onTap: this.passwordOk ? this.submit : null,
            ),
            const SizedBox(height: Space.s300),
            TextButton(
              onPressed: () => this.show(_Form.reset),
              child: const Text(
                "Lost the recovery code too? Reset the account by email",
                textAlign: TextAlign.center,
                // Two lines on a phone, which the button's style crowds.
                style: TextStyle(height: 1.35),
              ),
            ),
          ],
        );
      case _Form.reset:
        return _ResetPage(
          store: store,
          onBack: () => this.show(_Form.recover),
          onSignIn: () => this.show(_Form.signIn),
        );
      case _Form.waitlist:
        return _WaitlistPage(
          store: store,
          onBack: back,
          onSignUp: () => this.show(_Form.signUp),
        );
    }
  }

  /// A sign-up may have reached the server, its answer lost.
  bool get signUpUnfinished => switch (this.widget.session) {
    SignedOutSessionView(:final signUpUnfinished) => signUpUnfinished,
    _ => false,
  };
}

/// The notices that the account is still the person's, under a new password,
/// which the sign-in form shows.
const _signInNotices = {ErrorKind.accountReset, ErrorKind.passwordChanged};

/// Why the last attempt failed, as `session` says. With kind
/// `accountDeleted`, `accountReset` or `passwordChanged`, it says instead
/// that the account was deleted or reset, or its password changed.
ErrorView? _sessionError(SessionView? session) => switch (session) {
  SignedOutSessionView(:final error) ||
  AwaitingCodeSessionView(:final error) => error,
  _ => null,
};

/// The code mailed to finish a sign-up or a sign-in. It stays up while the
/// client checks the code, with the step under way.
class _CodePage extends StatelessWidget {
  const _CodePage({
    required this.store,
    required this.awaiting,
    required this.code,
    required this.working,
    required this.error,
    required this.resent,
    required this.onEnter,
    required this.onResend,
    required this.onCancel,
  });

  final ClientStore store;
  final AwaitingCodeSessionView awaiting;
  final TextEditingController code;

  /// The client checks the code.
  final WorkingSessionView? working;
  final ErrorView? error;

  /// A new code was asked for.
  final bool resent;
  final VoidCallback onEnter;
  final VoidCallback onResend;
  final VoidCallback onCancel;

  @override
  Widget build(BuildContext context) {
    final signUp = this.awaiting.task == CodeTask.signUp;
    final email = this.awaiting.email;
    // The months of the plan that a sign-up's invite comps.
    final months = this.awaiting.inviteMonths;
    final working = this.working;
    final idle = working == null;
    final error = this.error;
    final codeError = error?.kind == ErrorKind.badCode ? error!.message : null;
    final other = codeError == null ? error?.message : null;
    final secondary = _secondaryStyle(context);
    return _FormPage(
      onBack: idle ? this.onCancel : null,
      body: [
        const HeadingText(text: "Check your email"),
        SubheadingText(
          text: signUp
              ? "Enter the code we sent to $email. The code works for 10 "
                    "minutes."
              : "Enter the sign-in code we sent to $email. The code works "
                    "for 10 minutes.",
        ),
        const SizedBox(height: Space.s600),
        MailedCodeField(
          controller: this.code,
          enabled: idle,
          errorText: codeError,
          onSubmitted: this.onEnter,
        ),
        if (this.resent) ...[
          const SizedBox(height: Space.s300),
          const DoneNote(resentNote),
        ],
        if (months > 0) ...[
          const SizedBox(height: Space.s400),
          Text(
            months == 1
                ? "This invite includes your first month free."
                : "This invite includes your first $months months free.",
            style: secondary,
          ),
        ],
        if (!signUp) ...[
          const SizedBox(height: Space.s400),
          Text(
            "Signing in with your account number takes no code.",
            style: secondary,
          ),
        ],
        if (this.awaiting.mailKept) ...[
          const SizedBox(height: Space.s400),
          FakeMailNote(server: this.store.server, email: email),
        ],
        const SizedBox(height: Space.s400),
        ErrorMessageSection(
          other == null
              ? null
              : ErrorMessage(
                  title: signUp
                      ? "Couldn't create the account"
                      : "Couldn't sign in",
                  message: other,
                ),
        ),
        if (working != null)
          Row(
            children: [
              const Spinner(size: 16),
              const SizedBox(width: Space.s200),
              Flexible(child: Text(stepLabel(working.step), style: secondary)),
            ],
          ),
        const SizedBox(height: Space.s600),
      ],
      buttons: [
        ValueListenableBuilder(
          valueListenable: this.code,
          builder: (context, code, _) => LxFilledButton(
            label: Text(signUp ? "Create account" : "Sign in"),
            onTap: idle && code.text.trim().isNotEmpty ? this.onEnter : null,
          ),
        ),
        const SizedBox(height: Space.s300),
        TextButton(
          onPressed: idle ? this.onResend : null,
          child: const Text("Send a new code"),
        ),
        TextButton(
          onPressed: idle ? this.onCancel : null,
          child: Text(signUp ? "Use another email" : "Back"),
        ),
      ],
    );
  }
}

/// Asks lexe.bot to mail the account's address a link that resets the
/// account, for when its password and recovery code are both lost. lexe.bot
/// answers the same whether or not an account has the address. The link
/// opens in a browser, and the app then signs in with the new password.
class _ResetPage extends StatefulWidget {
  const _ResetPage({
    required this.store,
    required this.onBack,
    required this.onSignIn,
  });

  final ClientStore store;
  final VoidCallback onBack;
  final VoidCallback onSignIn;

  @override
  State<_ResetPage> createState() => _ResetPageState();
}

class _ResetPageState extends State<_ResetPage> {
  static const String mailedNote =
      "If an account has this address, we've mailed a link to the address.";

  final TextEditingController email = TextEditingController();

  /// lexe.bot is asked, and hasn't answered.
  bool asking = false;

  /// Why the last ask failed.
  ErrorView? error;

  /// lexe.bot took the address in the field, which hasn't changed since.
  bool mailed = false;

  @override
  void dispose() {
    this.email.dispose();
    super.dispose();
  }

  Future<void> ask() async {
    // A password manager saves the address as its field holds it.
    final email = this.email.text.trim();
    if (email != this.email.text) this.email.text = email;
    if (email.isEmpty || this.asking) return;
    this.setState(() => this.asking = true);
    final error = await this.widget.store.askReset(email);
    if (!this.mounted) return;
    this.setState(() {
      this.asking = false;
      this.error = error;
      this.mailed = error == null;
    });
    announce(this.context, error?.message ?? mailedNote);
  }

  @override
  Widget build(BuildContext context) {
    final error = this.error;
    final emailError = error?.kind == ErrorKind.email ? error!.message : null;
    final other = emailError == null ? error?.message : null;
    return _FormPage(
      onBack: this.widget.onBack,
      body: [
        const HeadingText(text: "Reset the account by email"),
        const SubheadingText(
          text:
              "We'll mail a link to your account's email. You keep the "
              "account number, plan and credits, but lose the chats and "
              "files.",
        ),
        const SizedBox(height: Space.s600),
        TextField(
          controller: this.email,
          autofocus: true,
          enabled: !this.asking,
          keyboardType: TextInputType.emailAddress,
          autofillHints: const [AutofillHints.email],
          autocorrect: false,
          onChanged: (_) => this.setState(() => this.mailed = false),
          onSubmitted: (_) => this.ask(),
          decoration: InputDecoration(
            labelText: "Email",
            errorText: emailError,
            errorMaxLines: 3,
          ),
        ),
        if (this.mailed) ...[
          const SizedBox(height: Space.s400),
          const DoneNote(mailedNote),
          const SizedBox(height: Space.s200),
          Text(
            "Open the link in a browser to reset the account, then sign in "
            "here with the new password.",
            style: _secondaryStyle(context),
          ),
        ],
        const SizedBox(height: Space.s400),
        ErrorMessageSection(
          other == null
              ? null
              : ErrorMessage(title: "Couldn't send the link", message: other),
        ),
        const SizedBox(height: Space.s600),
      ],
      buttons: [
        ValueListenableBuilder(
          valueListenable: this.email,
          builder: (context, email, _) => LxFilledButton(
            label: this.asking
                ? const Spinner(size: 16)
                : const Text("Send the link"),
            onTap: !this.asking && email.text.trim().isNotEmpty
                ? this.ask
                : null,
          ),
        ),
        if (this.mailed) ...[
          const SizedBox(height: Space.s300),
          TextButton(
            onPressed: this.widget.onSignIn,
            child: const Text("Sign in"),
          ),
        ],
      ],
    );
  }
}

/// Asks lexe.bot to mail an address a link that confirms its place on the
/// waiting list for an invite. lexe.bot answers the same whatever the
/// address, so the page never says whether one is on the list. The link
/// opens in a browser.
class _WaitlistPage extends StatefulWidget {
  const _WaitlistPage({
    required this.store,
    required this.onBack,
    required this.onSignUp,
  });

  final ClientStore store;
  final VoidCallback onBack;

  /// Off to sign up, which lexe.bot said needs no invite.
  final VoidCallback onSignUp;

  @override
  State<_WaitlistPage> createState() => _WaitlistPageState();
}

class _WaitlistPageState extends State<_WaitlistPage> {
  static const String mailedNote = "Check your mail to confirm your place.";

  final TextEditingController email = TextEditingController();

  /// lexe.bot is asked, and hasn't answered.
  bool joining = false;

  /// Why the last join failed.
  ErrorView? error;

  /// lexe.bot took the address in the field, which hasn't changed since.
  bool mailed = false;

  @override
  void dispose() {
    this.email.dispose();
    super.dispose();
  }

  Future<void> join() async {
    // A password manager saves the address as its field holds it.
    final email = this.email.text.trim();
    if (email != this.email.text) this.email.text = email;
    if (email.isEmpty || this.joining) return;
    this.setState(() => this.joining = true);
    final error = await this.widget.store.joinWaitlist(email);
    if (!this.mounted) return;
    this.setState(() {
      this.joining = false;
      this.error = error;
      this.mailed = error == null;
    });
    announce(this.context, error?.message ?? mailedNote);
  }

  @override
  Widget build(BuildContext context) {
    final error = this.error;
    final emailError = error?.kind == ErrorKind.email ? error!.message : null;
    final other = emailError == null ? error?.message : null;
    final open = error?.kind == ErrorKind.signupOpen;
    return _FormPage(
      onBack: this.widget.onBack,
      body: [
        const HeadingText(text: "Join the waiting list"),
        const SubheadingText(
          text:
              "lexe.bot is invite-only for now. Confirm your address, and "
              "we'll mail you an invite when there is room.",
        ),
        const SizedBox(height: Space.s600),
        TextField(
          controller: this.email,
          autofocus: true,
          enabled: !this.joining,
          keyboardType: TextInputType.emailAddress,
          autofillHints: const [AutofillHints.email],
          autocorrect: false,
          onChanged: (_) => this.setState(() => this.mailed = false),
          onSubmitted: (_) => this.join(),
          decoration: InputDecoration(
            labelText: "Email",
            errorText: emailError,
            errorMaxLines: 3,
          ),
        ),
        if (this.mailed) ...[
          const SizedBox(height: Space.s400),
          const DoneNote(mailedNote),
          const SizedBox(height: Space.s200),
          Text(
            "The link in the mail works for an hour, and opens in a browser.",
            style: _secondaryStyle(context),
          ),
        ],
        const SizedBox(height: Space.s400),
        ErrorMessageSection(
          other == null
              ? null
              : ErrorMessage(title: "Couldn't join", message: other),
        ),
        const SizedBox(height: Space.s600),
      ],
      buttons: [
        if (open)
          LxFilledButton(
            label: const Text("Create an account"),
            onTap: this.widget.onSignUp,
          )
        else
          ValueListenableBuilder(
            valueListenable: this.email,
            builder: (context, email, _) => LxFilledButton(
              label: this.joining
                  ? const Spinner(size: 16)
                  : const Text("Join"),
              onTap: !this.joining && email.text.trim().isNotEmpty
                  ? this.join
                  : null,
            ),
          ),
      ],
    );
  }
}

/// A form's small print, under its fields.
TextStyle _secondaryStyle(BuildContext context) =>
    context.fonts.fontUI.copyWith(
      color: LxPalette.of(context).fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );

/// News, such as that the account was deleted or reset, which isn't a
/// failure, so it shows plainly.
class _Notice extends StatelessWidget {
  const _Notice(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => Semantics(
    liveRegion: true,
    child: Text(
      this.text,
      style: context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).foreground,
        fontSize: Fonts.size300,
        height: 1.4,
      ),
    ),
  );
}

/// lexe.bot, in a sentence, and the ways in.
class _Landing extends StatelessWidget {
  const _Landing({
    required this.onShow,
    required this.inviteOnly,
    required this.notice,
    required this.unfinished,
  });

  final ValueChanged<_Form> onShow;

  /// Signing up needs an invite, so the landing offers the waiting list
  /// beside it.
  final bool inviteOnly;

  /// That the account was deleted, here or elsewhere.
  final String? notice;

  /// The offer to finish or discard a sign-up whose answer was lost.
  final Widget? unfinished;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(Space.s500),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const Align(
                    alignment: Alignment.centerLeft,
                    child: LxLogo(size: Fonts.size700),
                  ),
                  if (this.notice case final notice?) ...[
                    const SizedBox(height: Space.s500),
                    _Notice(notice),
                  ],
                  if (this.unfinished != null) ...[
                    const SizedBox(height: Space.s500),
                    this.unfinished!,
                  ],
                  const SizedBox(height: Space.s600),
                  Text(
                    "An AI agent with its own computer.",
                    style: context.fonts.fontHeadline.copyWith(
                      color: p.foreground,
                      fontSize: Fonts.size800,
                      height: 1.1,
                    ),
                  ),
                  const SizedBox(height: Space.s400),
                  Text(
                    "The agent works while you're away. Only your devices "
                    "can decrypt your chats and the agent's files, so only "
                    "you can see what the agent does.",
                    style: context.fonts.fontUI.copyWith(
                      color: p.fgSecondary,
                      fontSize: Fonts.size300,
                      height: 1.5,
                    ),
                  ),
                  const SizedBox(height: Space.s800),
                  if (this.inviteOnly) ...[
                    Text(
                      "lexe.bot is invite-only for now.",
                      style: context.fonts.fontUI.copyWith(
                        color: p.foreground,
                        fontSize: Fonts.size300,
                        height: 1.4,
                      ),
                    ),
                    const SizedBox(height: Space.s400),
                    LxFilledButton(
                      label: const Text("I have an invite code"),
                      onTap: () => this.onShow(_Form.signUp),
                    ),
                    const SizedBox(height: Space.s300),
                    OutlinedButton(
                      onPressed: () => this.onShow(_Form.waitlist),
                      child: const Text("Join the waiting list"),
                    ),
                  ] else
                    LxFilledButton(
                      label: const Text("Create an account"),
                      onTap: () => this.onShow(_Form.signUp),
                    ),
                  const SizedBox(height: Space.s300),
                  OutlinedButton(
                    onPressed: () => this.onShow(_Form.signIn),
                    child: const Text("Sign in"),
                  ),
                  const SizedBox(height: Space.s300),
                  TextButton(
                    onPressed: () => this.onShow(_Form.recover),
                    child: const Text("Recover with a recovery code"),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// A sign-up whose answer was lost, which may have gone through: finish it
/// with the same password, or discard it.
class _UnfinishedSignUp extends StatelessWidget {
  const _UnfinishedSignUp({required this.onFinish, required this.onDiscard});

  final VoidCallback onFinish;
  final VoidCallback onDiscard;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Container(
      padding: const EdgeInsets.all(Space.s400),
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.warning),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            "Your sign-up didn't finish",
            style: context.fonts.fontUI.copyWith(
              color: p.foreground,
              fontVariations: [context.fonts.weightSemiBold],
            ),
          ),
          const SizedBox(height: Space.s200),
          Text(
            "The sign-up may have reached lexe.bot, so finish it with the "
            "same password, or discard it and start again.",
            style: context.fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size200,
              height: 1.4,
            ),
          ),
          const SizedBox(height: Space.s300),
          Row(
            mainAxisAlignment: MainAxisAlignment.end,
            children: [
              TextButton(
                onPressed: this.onDiscard,
                child: const Text("Discard"),
              ),
              const SizedBox(width: Space.s200),
              FilledButton(
                onPressed: this.onFinish,
                style: FilledButton.styleFrom(minimumSize: const Size(96, 40)),
                child: const Text("Finish"),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

/// Signing in's email or account number. A number is typed or pasted with or
/// without its spaces, and kept bare, `1234567894`, as a password manager
/// saves it.
class _NameField extends StatelessWidget {
  const _NameField({
    super.key,
    required this.controller,
    required this.autofocus,
    required this.errorText,
  });

  final _NameController controller;
  final bool autofocus;
  final String? errorText;

  @override
  Widget build(BuildContext context) => TextField(
    controller: this.controller,
    autofocus: this.autofocus,
    keyboardType: TextInputType.emailAddress,
    autofillHints: const [AutofillHints.username],
    autocorrect: false,
    textInputAction: TextInputAction.next,
    inputFormatters: [_BareNumberFormatter()],
    decoration: InputDecoration(
      labelText: "Email or account number",
      errorText: this.errorText,
      errorMaxLines: 3,
    ),
  );
}

/// Draws a number in its groups, `1234 567 894`, though it holds it bare.
class _NameController extends TextEditingController {
  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    final text = this.text;
    if (!RegExp(r"^\d+$").hasMatch(text)) {
      return super.buildTextSpan(
        context: context,
        style: style,
        withComposing: withComposing,
      );
    }
    // Groups of 4, 3, and the rest.
    final groups = [
      for (final (start, end) in [(0, 4), (4, 7), (7, text.length)])
        if (start < text.length) text.substring(start, min(end, text.length)),
    ];
    return spacedGroups(context, groups, style ?? const TextStyle());
  }
}

/// Drops the spaces from a number, which [_NameController] draws.
class _BareNumberFormatter extends TextInputFormatter {
  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    final text = newValue.text;
    if (!RegExp(r"^[\d\s]*\s[\d\s]*$").hasMatch(text)) return newValue;
    // The caret stays after the same digit.
    final caret = newValue.selection.isValid
        ? bareAccountNumber(text.substring(0, newValue.selection.end)).length
        : null;
    final bare = bareAccountNumber(text);
    return TextEditingValue(
      text: bare,
      selection: TextSelection.collapsed(offset: caret ?? bare.length),
    );
  }
}

/// The client at work on signing up, in, recovering or unlocking: each step,
/// done, under way or to come.
class WorkingPage extends StatelessWidget {
  const WorkingPage({super.key, required this.working});

  final WorkingSessionView working;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final title = switch (this.working.task) {
      SessionTask.signUp => "Creating your account",
      SessionTask.signIn => "Signing in",
      SessionTask.recover => "Recovering your account",
      SessionTask.unlock => "Unlocking",
      SessionTask.signOut => "Signing out",
    };
    final steps = this.working.steps;
    final current = steps.indexOf(this.working.step);
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(Space.s500),
            child: ConstrainedBox(
              // The padding is outside this box, so it comes off the 420.
              constraints: const BoxConstraints(maxWidth: 420 - 2 * Space.s500),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    title,
                    style: context.fonts.fontHeadline.copyWith(
                      color: p.foreground,
                    ),
                  ),
                  if (steps.contains(SessionStep.stretching)) ...[
                    const SizedBox(height: Space.s300),
                    Text(
                      "Checking your password takes a few seconds on "
                      "purpose, so that guessing your password takes far "
                      "longer.",
                      style: context.fonts.fontUI.copyWith(
                        color: p.fgSecondary,
                        height: 1.45,
                      ),
                    ),
                  ],
                  const SizedBox(height: Space.s600),
                  for (final (i, step) in steps.indexed)
                    _Step(label: stepLabel(step), state: i.compareTo(current)),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// What the client does at `step`.
String stepLabel(SessionStep step) => switch (step) {
  SessionStep.contacting => "Contacting lexe.bot",
  SessionStep.stretching => "Checking your password",
  SessionStep.unlocking => "Unlocking your account",
  SessionStep.syncing => "Loading your chats",
  SessionStep.clearing => "Clearing this device",
};

class _Step extends StatelessWidget {
  const _Step({required this.label, required this.state});

  final String label;

  /// Below zero: done; zero: under way; above zero: to come.
  final int state;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final color = this.state > 0 ? p.fgSecondary : p.foreground;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.s200),
      child: Row(
        children: [
          SizedBox.square(
            dimension: 22,
            child: Center(
              child: switch (this.state) {
                < 0 => Icon(LxIcons.done, size: 22, color: p.success, fill: 1),
                0 => Spinner(size: 18, color: p.foreground),
                _ => Container(
                  width: 8,
                  height: 8,
                  decoration: BoxDecoration(
                    color: p.border,
                    shape: BoxShape.circle,
                  ),
                ),
              },
            ),
          ),
          const SizedBox(width: Space.s300),
          Flexible(
            child: Text(
              this.label,
              style: context.fonts.fontUI.copyWith(
                color: color,
                fontVariations: [
                  this.state == 0
                      ? context.fonts.weightMedium
                      : context.fonts.weightNormal,
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// The code that replaces the account's, which works until lexe.bot takes
/// this one: whether it is being sent, why the last send failed, whether
/// lexe.bot may have taken it, and what Cancel, which drops it, does.
typedef RecoveryCodeReplacing = ({
  bool sending,
  String? error,
  bool maybeTaken,
  VoidCallback onCancel,
});

/// A new account's recovery code, shown once. The user saves it, says so,
/// and goes on. A replacement's new code shows the same way, as `replacing`
/// says.
class RecoveryCodePage extends StatefulWidget {
  const RecoveryCodePage({
    super.key,
    required this.store,
    required this.account,
    required this.code,
    required this.email,
    this.replacing,
  });

  final ClientStore store;

  /// As `1234 567 894`.
  final String account;

  /// In groups of four.
  final String code;

  /// The account's sign-in name, if it has one; else its number is.
  final String? email;

  final RecoveryCodeReplacing? replacing;

  @override
  State<RecoveryCodePage> createState() => _RecoveryCodePageState();
}

class _RecoveryCodePageState extends State<RecoveryCodePage> {
  bool saved = false;

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    final account = this.widget.account;
    final code = this.widget.code;
    final email = this.widget.email;
    final replacing = this.widget.replacing;
    final sending = replacing?.sending ?? false;
    final groups = code.split(RegExp(r"[\s-]+"));
    // Without an email, the user has two things to save, so Copy gives both,
    // with how they sign in; with one, the code alone.
    final copied = email == null
        ? "Account number: ${bareAccountNumber(account)}\n"
              "Recovery code:  $code\n"
              "\n"
              "You sign in with your account number and your password. The "
              "recovery code lets you back in if you forget your password. "
              "Anyone who has the code can read your chats. Keep the number "
              "and the code somewhere safe, such as a password manager. If "
              "you lose the code, or someone else may have seen the code, "
              "make a new code in Settings.\n"
        : code;
    final codeGroups = Wrap(
      spacing: Space.s300,
      runSpacing: Space.s200,
      children: [
        for (final group in groups)
          Text(
            group,
            style: Fonts.fontMono.copyWith(
              color: p.foreground,
              fontSize: Fonts.size400,
              fontWeight: FontWeight.w600,
            ),
          ),
      ],
    );
    return _FormPage(
      onBack: replacing == null || sending ? null : replacing.onCancel,
      body: [
        if (replacing == null) ...const [
          HeadingText(text: "Save your recovery code"),
          SubheadingText(
            text:
                "If you forget your password, this code is the only way back "
                "to your chats and files. Without the code, an account with "
                "an email can only be reset to empty. You won't see the code "
                "again.",
          ),
        ] else ...const [
          HeadingText(text: "Save your new recovery code"),
          SubheadingText(
            text:
                "Once you continue, the new code replaces your old code, "
                "which then stops working. If you forget your password, this "
                "code is the only way back to your chats and files.",
          ),
        ],
        if (email == null) ...[
          const SizedBox(height: Space.s300),
          Text(
            "You sign in with your account number and your password.",
            style: context.fonts.fontUI.copyWith(
              color: p.foreground,
              fontSize: Fonts.size300,
              fontVariations: [context.fonts.weightMedium],
              height: 1.2,
            ),
          ),
        ],
        const SizedBox(height: Space.s600),
        Container(
          padding: const EdgeInsets.all(Space.s400),
          decoration: BoxDecoration(
            color: p.surface,
            borderRadius: BorderRadius.circular(LxRadius.r300),
            border: Border.all(color: p.border),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (email == null) ...[
                _Labelled(
                  label: "Account number",
                  child: AccountNumber(
                    account,
                    style: context.fonts.fontUI.copyWith(
                      fontSize: Fonts.size500,
                      fontVariations: [context.fonts.weightMedium],
                    ),
                  ),
                ),
                const SizedBox(height: Space.s400),
                _Labelled(label: "Recovery code", child: codeGroups),
              ] else
                codeGroups,
              const SizedBox(height: Space.s300),
              TextButton.icon(
                onPressed: () =>
                    copyText(context, copied, what: "Recovery code"),
                icon: const Icon(LxIcons.copy, size: 16),
                label: Text(email == null ? "Copy both" : "Copy"),
              ),
            ],
          ),
        ),
        const SizedBox(height: Space.s500),
        if (replacing?.error case final error?) ...[
          ErrorMessageSection(
            ErrorMessage(
              title: "Couldn't replace the recovery code",
              message: error,
            ),
          ),
          const SizedBox(height: Space.s300),
        ],
        CheckboxListTile(
          value: this.saved,
          onChanged: (saved) =>
              this.setState(() => this.saved = saved ?? false),
          controlAffinity: ListTileControlAffinity.leading,
          contentPadding: EdgeInsets.zero,
          title: Text(
            replacing == null
                ? "I saved my recovery code somewhere safe"
                : "I saved my new recovery code somewhere safe",
          ),
        ),
        const SizedBox(height: Space.s500),
      ],
      buttons: [
        LxFilledButton(
          label: sending
              ? const Spinner(size: 16)
              : Text(replacing?.error == null ? "Continue" : "Try again"),
          onTap: this.saved && !sending
              ? () => store.dispatch(const rs.RecoveryCodeSavedIntent())
              : null,
        ),
        if (replacing != null) ...[
          const SizedBox(height: Space.s300),
          TextButton(
            onPressed: sending ? null : replacing.onCancel,
            child: Text(replacing.maybeTaken ? "Close" : "Cancel"),
          ),
        ],
      ],
    );
  }
}

class _Labelled extends StatelessWidget {
  const _Labelled({required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        this.label,
        style: context.fonts.fontUI.copyWith(
          color: LxPalette.of(context).fgSecondary,
          fontSize: Fonts.size100,
        ),
      ),
      const SizedBox(height: Space.s100),
      this.child,
    ],
  );
}

/// Before an account's first use on this device, if `asksModelConsent`:
/// where what the user sends goes, and their agreement, which the device
/// keeps until it signs out. Nothing else of the account shows until they
/// agree or sign out.
class ModelConsentPage extends StatelessWidget {
  const ModelConsentPage({super.key, required this.store});

  final ClientStore store;

  @override
  Widget build(BuildContext context) => _FormPage(
    body: const [
      HeadingText(text: "Before you start"),
      SubheadingText(
        text:
            "To answer you, your agent sends what you write, your files and "
            "what it reads to an AI model. The models run in hardware "
            "enclaves at Tinfoil. Neither Tinfoil nor Lexe can read what is "
            "sent.",
      ),
      SizedBox(height: Space.s300),
      SubheadingText(
        text:
            "When your agent searches the web, the words of the search go on "
            "to the search provider Exa, without your identity.",
      ),
      SizedBox(height: Space.s300),
      SubheadingText(
        text: "Nothing of yours is used for ads or to train a model.",
      ),
      SizedBox(height: Space.s500),
    ],
    buttons: [
      LxFilledButton(
        label: const Text("Agree and continue"),
        onTap: () => this.store.dispatch(const rs.ConsentToModelsIntent()),
      ),
      const SizedBox(height: Space.s300),
      TextButton(
        onPressed: () => confirmSignOut(context, this.store),
        child: const Text("Sign out"),
      ),
    ],
  );
}

/// Under the sign-up's button: that creating an account agrees to the terms
/// and the privacy policy, each named as a link to its page.
class _AgreementLine extends StatefulWidget {
  const _AgreementLine();

  @override
  State<_AgreementLine> createState() => _AgreementLineState();
}

class _AgreementLineState extends State<_AgreementLine> {
  final TapGestureRecognizer toTerms = TapGestureRecognizer()
    ..onTap = () => unawaited(openLink(terms));
  final TapGestureRecognizer toPrivacy = TapGestureRecognizer()
    ..onTap = () => unawaited(openLink(privacyPolicy));

  @override
  void dispose() {
    this.toTerms.dispose();
    this.toPrivacy.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    TextSpan link(String text, TapGestureRecognizer recognizer) => TextSpan(
      text: text,
      style: TextStyle(
        color: p.link,
        decoration: TextDecoration.underline,
        decorationColor: p.link.withValues(alpha: 0.5),
      ),
      recognizer: recognizer,
      mouseCursor: SystemMouseCursors.click,
    );
    return Text.rich(
      TextSpan(
        children: [
          const TextSpan(text: "By creating an account you agree to the "),
          link("Terms", this.toTerms),
          const TextSpan(text: " and the "),
          link("Privacy Policy", this.toPrivacy),
          const TextSpan(text: "."),
        ],
      ),
      textAlign: TextAlign.center,
      style: context.fonts.fontUI.copyWith(
        color: p.fgSecondary,
        fontSize: Fonts.size100,
        height: 1.35,
      ),
    );
  }
}

/// Locked: the password unlocks it again, or the user signs out.
class UnlockPage extends StatefulWidget {
  const UnlockPage({
    super.key,
    required this.store,
    required this.account,
    this.error,
    this.working,
  });

  final ClientStore store;

  /// As `1234 567 894`.
  final String account;
  final ErrorView? error;
  final WorkingSessionView? working;

  @override
  State<UnlockPage> createState() => _UnlockPageState();
}

class _UnlockPageState extends State<UnlockPage> {
  final TextEditingController password = TextEditingController();

  @override
  void didUpdateWidget(UnlockPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    // A failed attempt clears the field.
    if (this.widget.error != null && oldWidget.error != this.widget.error) {
      this.password.clear();
    }
  }

  @override
  void dispose() {
    this.password.dispose();
    super.dispose();
  }

  void unlock() {
    if (this.password.text.isEmpty) return;
    this.widget.store.dispatch(rs.UnlockIntent(password: this.password.text));
  }

  @override
  Widget build(BuildContext context) {
    final working = this.widget.working;
    if (working != null) return WorkingPage(working: working);
    return _FormPage(
      body: [
        const _NoticeIcon(LxIcons.lock),
        const HeadingText(text: "Unlock lexe.bot"),
        SubheadingText(
          text: "Account ${this.widget.account} is locked on this device.",
        ),
        const SizedBox(height: Space.s600),
        PasswordField(
          controller: this.password,
          label: "Password",
          autofocus: true,
          errorText: this.widget.error?.message,
          onSubmitted: this.unlock,
          // Keeps the error, under the field, above a phone's keyboard.
          scrollPadding: EdgeInsets.only(
            bottom: MediaQuery.textScalerOf(context).scale(48),
          ),
        ),
        const SizedBox(height: Space.s500),
      ],
      buttons: [
        LxFilledButton(label: const Text("Unlock"), onTap: this.unlock),
        const SizedBox(height: Space.s300),
        Wrap(
          alignment: WrapAlignment.center,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Text(
              "Not you?",
              style: context.fonts.fontUI.copyWith(
                color: LxPalette.of(context).fgSecondary,
              ),
            ),
            TextButton(
              onPressed: () => confirmSignOut(context, this.widget.store),
              child: const Text("Sign out"),
            ),
          ],
        ),
      ],
    );
  }
}

/// Asks to be sure, and signs out.
Future<void> confirmSignOut(BuildContext context, ClientStore store) async {
  final p = LxPalette.of(context);
  // While locked, the account's email is unknown, so this names the number.
  final hasEmail = switch (store.session.value) {
    ReadySessionView(:final account) => account.email != null,
    _ => false,
  };
  final back = hasEmail
      ? "To sign back in, you'll need your password, and your email or "
            "account number."
      : "To sign back in, you'll need your account number and password.";
  final kept = switch (store.settings.value) {
    SettingsView(deposit: KeptDepositView(:final expiresAt)) =>
      " lexe.cloud holds Cloud's key until "
          "${date_format.formatDay(expiresAt * 1000)}, so your routines keep "
          "running. To stop your routines, turn the routines off first.",
    _ => "",
  };
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => AppAlertDialog(
      title: const Text("Sign out of this device?"),
      content: SizedBox(
        width: 380,
        child: Text(
          "$back$kept",
          style: context.fonts.fontUI.copyWith(
            color: p.fgSecondary,
            height: 1.4,
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: const Text("Cancel"),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
          child: const Text("Sign out"),
        ),
      ],
    ),
  );
  if (confirmed ?? false) store.dispatch(const rs.SignOutIntent());
}

/// A page that says one thing, with an icon and at most one action.
class _NoticePage extends StatelessWidget {
  const _NoticePage({
    required this.icon,
    required this.title,
    required this.body,
    this.status,
    this.error,
    this.errorTitle,
    this.buttons = const [],
  });

  final IconData icon;
  final String title;
  final String body;

  /// Under the body, as an update's progress.
  final Widget? status;

  final ErrorView? error;

  /// What the error is about, over its message.
  final String? errorTitle;
  final List<Widget> buttons;

  @override
  Widget build(BuildContext context) => _FormPage(
    body: [
      _NoticeIcon(this.icon),
      HeadingText(text: this.title),
      SubheadingText(text: this.body),
      if (this.status case final status?) ...[
        const SizedBox(height: Space.s500),
        status,
      ],
      const SizedBox(height: Space.s400),
      ErrorMessageSection(
        this.error == null
            ? null
            : ErrorMessage(
                title: this.errorTitle,
                message: this.error!.message,
              ),
      ),
      const SizedBox(height: Space.s600),
    ],
    buttons: this.buttons,
  );
}

/// What a notice is about, in a circle above its heading.
class _NoticeIcon extends StatelessWidget {
  const _NoticeIcon(this.icon);

  final IconData icon;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Align(
      alignment: Alignment.centerLeft,
      child: Container(
        margin: const EdgeInsets.only(top: Space.s600),
        width: 64,
        height: 64,
        decoration: BoxDecoration(
          color: p.surface,
          shape: BoxShape.circle,
          border: Border.all(color: p.border),
        ),
        child: Icon(this.icon, size: 28, fill: 1),
      ),
    );
  }
}

/// The account is open in another window or process on this device, and
/// one at a time may have it.
class OpenElsewherePage extends StatelessWidget {
  const OpenElsewherePage({super.key, required this.onUseHere, this.error});

  /// Asks the window that has the account to let it go.
  final VoidCallback onUseHere;

  /// Why the last `use_here` didn't take it.
  final ErrorView? error;

  @override
  Widget build(BuildContext context) => _NoticePage(
    icon: LxIcons.openElsewhere,
    title: "lexe.bot is open elsewhere",
    body:
        "One window at a time can have your account. Use your account "
        "here, and the other window stops using your account.",
    error: this.error,
    buttons: [
      LxFilledButton(label: const Text("Use here"), onTap: this.onUseHere),
    ],
  );
}

/// What this device keeps couldn't be read, so the client does nothing
/// until it starts again.
class FailedPage extends StatefulWidget {
  const FailedPage({
    super.key,
    required this.error,
    this.onRestart,
    this.onReset,
  });

  final ErrorView error;
  final VoidCallback? onRestart;

  /// Forgets everything this device keeps, and signs out. Null unless the
  /// client can't read what it keeps.
  final VoidCallback? onReset;

  @override
  State<FailedPage> createState() => _FailedPageState();
}

class _FailedPageState extends State<FailedPage> {
  /// A reset was sent, and hasn't failed since.
  bool resetting = false;

  @override
  void didUpdateWidget(FailedPage old) {
    super.didUpdateWidget(old);
    // A reset that failed fails the session anew, with its own error.
    if (this.widget.error != old.error) this.resetting = false;
  }

  Future<void> reset() async {
    final confirmed = await confirmForGood(
      this.context,
      title: "Reset this device?",
      body:
          "Resetting removes your account from this device and signs you "
          "out. Nothing in your account is deleted. To sign in again you need "
          "your account number and your password. Messages that hadn't been "
          "sent from here are lost.",
      action: "Reset",
    );
    if (!confirmed || !this.mounted) return;
    this.setState(() => this.resetting = true);
    this.widget.onReset?.call();
  }

  @override
  Widget build(BuildContext context) {
    final error = this.widget.error;
    final onRestart = this.widget.onRestart;
    final onReset = this.widget.onReset;
    return _NoticePage(
      icon: LxIcons.error,
      title: "lexe.bot couldn't start",
      body: onReset != null
          ? "lexe.bot couldn't read what this device keeps for it. A newer "
                "version of lexe.bot may have written the data, so update "
                "lexe.bot first. If updating doesn't help, you can reset this "
                "device."
          : onRestart == null
          ? "lexe.bot couldn't read what this device keeps. Quit lexe.bot and "
                "open lexe.bot again."
          : "lexe.bot couldn't read what this device keeps.",
      error: error,
      errorTitle: "Error details",
      buttons: [
        LxFilledButton(
          label: const Text("Copy error"),
          icon: const Icon(LxIcons.copy),
          onTap: () => copyText(context, error.message, what: "Error"),
        ),
        if (onRestart != null || onReset != null)
          const SizedBox(height: Space.s300),
        if (onRestart != null)
          TextButton(onPressed: onRestart, child: const Text("Try again")),
        if (onReset != null)
          TextButton(
            onPressed: this.resetting ? null : this.reset,
            child: const Text("Reset this device"),
          ),
      ],
    );
  }
}

/// lexe.bot's servers no longer take this version of the app, so it does
/// nothing until it is updated. With an updater, the page checks for the
/// update, downloads it and restarts into it. On Windows, in a flavor with a
/// Microsoft Store product, a button opens the product's page in the Store.
class UpdateRequiredPage extends StatelessWidget {
  const UpdateRequiredPage({
    super.key,
    required this.message,
    this.updater,
    required this.drafts,
    this.microsoftStoreId = cfg.microsoftStoreId,
  });

  /// The servers' words.
  final String message;

  final Updater? updater;

  /// The drafts that the restart carries, read as it starts.
  final CarriedDrafts? Function() drafts;

  final String? microsoftStoreId;

  @override
  Widget build(BuildContext context) {
    final updater = this.updater;
    if (updater == null) {
      return _NoticePage(
        icon: LxIcons.error,
        title: "Update lexe.bot",
        body: this.message,
        buttons: [
          if (this.microsoftStoreId case final id?
              when defaultTargetPlatform == TargetPlatform.windows)
            LxFilledButton(
              label: const Text("Open the Microsoft Store"),
              onTap: () =>
                  unawaited(openLink("ms-windows-store://pdp/?productid=$id")),
            ),
        ],
      );
    }

    return ValueListenableBuilder(
      valueListenable: updater.state,
      builder: (context, state, _) {
        Widget check(String label) =>
            LxFilledButton(label: Text(label), onTap: updater.check);
        return _NoticePage(
          icon: LxIcons.error,
          title: "Update lexe.bot",
          body: this.message,
          status: switch (state) {
            UpdateIdle() || UpdateFailed() => null,
            UpdateChecking() => const _UpdateProgress(
              label: "Looking for the update",
            ),
            UpdateDownloading() => const _UpdateProgress(
              label: "Downloading the update",
            ),
            UpToDate() => const SubheadingText(
              text: "There's no newer version yet. Check again soon.",
            ),
            UpdateReady(:final version) => _UpdateProgress(
              done: true,
              label: "lexe.bot $version",
            ),
          },
          error: switch (state) {
            UpdateFailed(:final error) => ErrorView(
              kind: ErrorKind.other,
              message: error,
            ),
            _ => null,
          },
          errorTitle: "The update failed",
          buttons: [
            ?switch (state) {
              UpdateIdle() => check("Check for the update"),
              UpToDate() => check("Check again"),
              UpdateFailed() => check("Try again"),
              UpdateChecking() || UpdateDownloading() => null,
              UpdateReady() => LxFilledButton(
                label: const Text("Restart to update"),
                onTap: () => updater.install(this.drafts()),
              ),
            },
          ],
        );
      },
    );
  }
}

/// An update that is ready: a restart installs it, and "Later" hides the
/// page.
class UpdateReadyPage extends StatelessWidget {
  const UpdateReadyPage({
    super.key,
    required this.version,
    this.loses,
    required this.onRestart,
    required this.onLater,
  });

  final String version;

  /// What the restart loses, if anything.
  final String? loses;
  final VoidCallback onRestart;
  final VoidCallback onLater;

  @override
  Widget build(BuildContext context) => _NoticePage(
    icon: LxIcons.update,
    title: "Update ready",
    body: [
      "Restart to finish the update. Restarting takes a few seconds.",
      ?this.loses,
    ].join(" "),
    status: _UpdateProgress(done: true, label: "lexe.bot ${this.version}"),
    buttons: [
      LxFilledButton(
        label: const Text("Restart to update"),
        onTap: this.onRestart,
      ),
      const SizedBox(height: Space.s300),
      TextButton(onPressed: this.onLater, child: const Text("Later")),
    ],
  );
}

/// An update's bar, full once it is `done`, and what it is under it.
class _UpdateProgress extends StatelessWidget {
  const _UpdateProgress({this.done = false, required this.label});

  final bool done;
  final String label;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        LinearProgressIndicator(
          value: this.done ? 1 : null,
          minHeight: 8,
          borderRadius: BorderRadius.circular(4),
          color: p.foreground,
          backgroundColor: p.sunken,
          semanticsLabel: this.label,
        ),
        const SizedBox(height: Space.s200),
        Text(
          this.label,
          style: context.fonts.fontUI.copyWith(
            color: p.fgSecondary,
            fontSize: Fonts.size200,
          ),
        ),
      ],
    );
  }
}

/// Sign-up's "What if I lose my password?", which opens to its answer.
class _LosePassword extends StatelessWidget {
  const _LosePassword();

  @override
  Widget build(BuildContext context) {
    final style = context.fonts.fontUI.copyWith(
      color: LxPalette.of(context).fgSecondary,
      fontSize: Fonts.size100,
    );
    return ExpansionTile(
      title: Text("What if I lose my password?", style: style),
      dense: true,
      tilePadding: EdgeInsets.zero,
      childrenPadding: const EdgeInsets.only(bottom: Space.s200),
      expandedAlignment: AlignmentDirectional.topStart,
      expandedCrossAxisAlignment: CrossAxisAlignment.start,
      shape: const Border(),
      collapsedShape: const Border(),
      children: [
        Text(
          "Your recovery code, which you get next, lets you set a new "
          "password. If you lose the password and the code, a link mailed to "
          "this address can reset your account. You then keep the account "
          "number, plan and credits, but lose the chats and files. Anyone "
          "who can read that mailbox can reset your account too.",
          style: style,
        ),
      ],
    );
  }
}
