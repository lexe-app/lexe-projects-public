// The app: its themes, its menus and shortcuts, the screen the session calls
// for, and over it, an update that is ready.

import 'dart:async' show StreamSubscription, Timer, unawaited;

import 'package:app_rs_dart/ffi/app_rs.dart' as app_rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AwaitingCodeSessionView,
        ErrorView,
        FailedSessionView,
        LockedSessionView,
        OpenElsewhereSessionView,
        ReadySessionView,
        RecoveryCodeSessionView,
        RunView,
        SessionTask,
        SignedOutSessionView,
        StartingSessionView,
        UpdateRequiredSessionView,
        WorkingSessionView;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/gestures.dart' show GestureBinding;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show HardwareKeyboard;
import 'package:lexe_bot/app_switcher.dart' show SwitcherPrivacy;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/cfg.dart' as cfg;
import 'package:lexe_bot/code_link.dart' show CodeLinks, CodeLinksScope;
import 'package:lexe_bot/file_edit.dart' show editsOf;
import 'package:lexe_bot/places.dart' show placesOf;
import 'package:lexe_bot/quit.dart' show onQuitAsked, quitQuestionOf;
import 'package:lexe_bot/route/home.dart' show HomeShell;
import 'package:lexe_bot/route/signed_out.dart'
    show
        FailedPage,
        ModelConsentPage,
        OpenElsewherePage,
        RecoveryCodePage,
        SignedOutFlow,
        UnlockPage,
        UpdateReadyPage,
        UpdateRequiredPage;
import 'package:lexe_bot/send_key.dart' show SendKey, SendKeyScope, SendWith;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxTheme;
import 'package:lexe_bot/updater.dart' show UpdateReady, Updater;
import 'package:lexe_bot/widget/components.dart'
    show LxLogo, asksModelConsent, isDesktop;
import 'package:lexe_bot/widget/incognito.dart'
    show confirmIncognitoQuit, incognitoLoss;
import 'package:lexe_bot/widget/mailed_code.dart' show showMailedCode;
import 'package:lexe_bot/widget/notices.dart' show AppNotices, noticeSender;

class LexeBotApp extends StatefulWidget {
  LexeBotApp({
    super.key,
    required this.store,
    Appearance? appearance,
    SendKey? sendKey,
    this.codeLinks,
    this.onRestart,
    this.updater,
  }) : this.appearance = appearance ?? Appearance(ThemeMode.system),
       this.sendKey = sendKey ?? SendKey(SendWith.enter);

  final ClientStore store;

  /// The theme, as chosen on this device.
  final Appearance appearance;

  /// The key that sends a message, as chosen on this device.
  final SendKey sendKey;

  /// The codes that mails' links bring.
  final CodeLinks? codeLinks;

  /// Starts the client again, as after it `failed`.
  final VoidCallback? onRestart;

  /// The Mac app's, in a build that has one.
  final Updater? updater;

  @override
  State<LexeBotApp> createState() => _LexeBotAppState();
}

class _LexeBotAppState extends State<LexeBotApp> {
  final AppNotices notices = AppNotices();

  @override
  Widget build(BuildContext context) => AppearanceScope(
    appearance: this.widget.appearance,
    child: SendKeyScope(
      sendKey: this.widget.sendKey,
      child: CodeLinksScope(
        links: this.widget.codeLinks,
        child: ValueListenableBuilder(
          valueListenable: this.widget.appearance,
          builder: (context, themeMode, _) => MaterialApp(
            title: cfg.appName,
            debugShowCheckedModeBanner: false,
            theme: LxTheme.light(),
            darkTheme: LxTheme.dark(),
            themeMode: themeMode,
            // The system bars' style on a page with no app bar to say it, as
            // the landing page. A new Android activity starts with another.
            builder: (context, child) => AnnotatedRegion(
              value: Theme.of(context).appBarTheme.systemOverlayStyle!,
              child: _TitleBarInset(
                child: switch (this.widget.updater) {
                  null => child!,
                  final updater => UpdateGate(
                    store: this.widget.store,
                    updater: updater,
                    child: child!,
                  ),
                },
              ),
            ),
            scaffoldMessengerKey: this.notices.window,
            navigatorObservers: [this.notices],
            home: SessionGate(
              store: this.widget.store,
              onRestart: this.widget.onRestart,
              updater: this.widget.updater,
            ),
          ),
        ),
      ),
    ),
  );
}

/// On macOS the window's content runs under its transparent title bar, so
/// the bar's height is padding at the top, which app bars and safe areas
/// keep clear.
class _TitleBarInset extends StatelessWidget {
  const _TitleBarInset({required this.child});

  /// The title bar's height, with the traffic lights.
  static const double height = 28.0;

  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (defaultTargetPlatform != TargetPlatform.macOS) return this.child;
    final media = MediaQuery.of(context);
    EdgeInsets inset(EdgeInsets padding) =>
        padding.copyWith(top: padding.top + height);
    return MediaQuery(
      data: media.copyWith(
        padding: inset(media.padding),
        viewPadding: inset(media.viewPadding),
      ),
      child: this.child,
    );
  }
}

/// The screen for the session: the signed-out flow, the recovery code,
/// unlocking, or the chats, after the agreement that a platform may ask for
/// before an account's first use on a device. Leaving `ready` closes every
/// page opened over the chats. Errors no view shows appear for a moment at
/// the bottom, and a mailed code that no code step takes, in a dialog. A
/// quit of the app is answered by [onQuitAsked].
class SessionGate extends StatefulWidget {
  const SessionGate({
    super.key,
    required this.store,
    this.onRestart,
    this.updater,
  });

  final ClientStore store;

  final VoidCallback? onRestart;

  final Updater? updater;

  @override
  State<SessionGate> createState() => _SessionGateState();
}

class _SessionGateState extends State<SessionGate> {
  ClientStore get store => this.widget.store;
  late final StreamSubscription<ErrorView> errors;

  /// What the credit's places say for a moment: a payment paid, a method
  /// changed.
  late final StreamSubscription<String> said;
  bool wasReady = false;

  /// The account number of the last lock, for the unlock that follows it.
  String lockedAccount = "";

  late final CodeLinks? codeLinks;

  /// The mailed code that the dialog shows, while it is open.
  ValueNotifier<String>? shownCode;

  late final AppLifecycleListener lifecycle;

  late final SwitcherPrivacy switcherPrivacy;

  /// Stops the pictures drawn going with the chats the store forgets.
  late final VoidCallback stopForgetting;

  @override
  void initState() {
    super.initState();
    this.codeLinks = CodeLinks.maybeOf(this.context)
      ?..addListener(this.showCode);
    this.showCode();
    this.store.session.addListener(this.onSession);
    this.errors = this.store.errors.listen(this.showError);
    this.said = placesOf(this.store).said.listen(this.showSaid);
    this.tellZone();
    this.lifecycle = AppLifecycleListener(
      onResume: this.tellZone,
      onExitRequested: () => onQuitAsked(
        this.store,
        mayLoseIncognito: () => confirmIncognitoQuit(this.context, this.store),
      ),
    );
    this.switcherPrivacy = SwitcherPrivacy(this.store);
    this.stopForgetting = this.store.onForget((_) => _dropDrawn());
  }

  /// Drops every picture Flutter keeps drawn, some of which may be of a chat
  /// that is gone.
  static void _dropDrawn() => PaintingBinding.instance.imageCache
    ..clear()
    ..clearLiveImages();

  @override
  void dispose() {
    this.stopForgetting();
    this.switcherPrivacy.dispose();
    this.lifecycle.dispose();
    this.codeLinks?.removeListener(this.showCode);
    this.store.session.removeListener(this.onSession);
    this.errors.cancel().ignore();
    this.said.cancel().ignore();
    super.dispose();
  }

  /// Tells the client this device's time zone, which each message carries:
  /// at start, and on each return to the app, as a trip may have changed it.
  void tellZone() =>
      this.store.dispatch(rs.SetTimeZoneIntent(tz: app_rs.localTimeZone()));

  void onSession() {
    final ready = this.store.session.value is ReadySessionView;
    if (this.wasReady && !ready) {
      Navigator.of(this.context).popUntil((route) => route.isFirst);
    }
    this.wasReady = ready;
    this.showCode();
  }

  /// Shows a mailed code that waits, once the session has a page to show it
  /// over, the lock screen's too. While the client works, a code step may
  /// come next, so the code waits, and after the frame that builds the step,
  /// the step has it.
  void showCode() {
    final links = this.codeLinks;
    if (links == null || !links.waiting) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (!this.mounted || !links.waiting) return;
        if (this.store.session.value
            case null || StartingSessionView() || WorkingSessionView()) {
          return;
        }
        unawaited(this.openCode(links.take()!));
      })
      ..ensureVisualUpdate();
  }

  /// Shows `code` in the dialog, which may be open on an older one.
  Future<void> openCode(String code) async {
    if (this.shownCode case final shown?) {
      shown.value = code;
      return;
    }
    await showMailedCode(this.context, this.shownCode = ValueNotifier(code));
    this.shownCode = null;
  }

  void showError(ErrorView error) => this.showSaid(error.message);

  void showSaid(String message) {
    noticeSender(this.context)(
      SnackBar(content: Text(message), width: isDesktop ? 420 : null),
    );
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: this.store.session,
    builder: (context, session, _) {
      if (session case LockedSessionView(:final account)) {
        this.lockedAccount = account;
      }
      return switch (session) {
        null || StartingSessionView() => const _Splash(),
        final WorkingSessionView working
            when working.task == SessionTask.unlock =>
          UnlockPage(
            store: this.store,
            account: this.lockedAccount,
            working: working,
          ),
        SignedOutSessionView() ||
        AwaitingCodeSessionView() ||
        WorkingSessionView() => SignedOutFlow(
          store: this.store,
          session: session,
        ),
        RecoveryCodeSessionView(:final account, :final code, :final email) =>
          RecoveryCodePage(
            store: this.store,
            account: account,
            code: code,
            email: email,
          ),
        LockedSessionView(:final account, :final error) => UnlockPage(
          store: this.store,
          account: account,
          error: error,
        ),
        ReadySessionView(:final account)
            when asksModelConsent && !account.modelConsent =>
          ModelConsentPage(store: this.store),
        ReadySessionView() => HomeShell(store: this.store),
        OpenElsewhereSessionView(:final error) => OpenElsewherePage(
          onUseHere: () => this.store.dispatch(const rs.UseHereIntent()),
          error: error,
        ),
        FailedSessionView(:final error, :final unreadable) => FailedPage(
          error: error,
          onRestart: this.widget.onRestart,
          onReset: unreadable
              ? () => this.store.dispatch(const rs.ResetDeviceIntent())
              : null,
        ),
        UpdateRequiredSessionView(:final message) => UpdateRequiredPage(
          message: message,
          updater: this.widget.updater,
          drafts: () => this.store.draftsToCarry,
        ),
      };
    },
  );
}

/// Over the app, the page of an update that is ready, once the app has seen
/// no key or pointer input for [quietTime], no chat's turn runs, and no edit
/// of a file has text that isn't saved or a save under way, so that it
/// interrupts neither the user's typing nor a turn they follow, and its
/// restart loses no edit. It says that the restart loses an incognito chat.
/// Once shown, the page stays until "Later" hides it for a day, or a
/// question about a quit takes its place. The must-update page has its own
/// restart.
class UpdateGate extends StatefulWidget {
  const UpdateGate({
    super.key,
    required this.store,
    required this.updater,
    required this.child,
  });

  final ClientStore store;
  final Updater updater;

  /// The app's navigator, kept as it is under the page.
  final Widget child;

  static const Duration quietTime = Duration(minutes: 1);

  @override
  State<UpdateGate> createState() => _UpdateGateState();
}

class _UpdateGateState extends State<UpdateGate> {
  late final Listenable changes = Listenable.merge([
    this.widget.updater.state,
    this.widget.store.session,
    this.widget.store.chats,
    editsOf(this.widget.store),
    quitQuestionOf(this.widget.store),
  ]);
  bool showing = false;

  /// Active until the app has seen no input for [UpdateGate.quietTime].
  late Timer quiet;

  /// Ends the day that "Later" hides the page for.
  Timer? later;

  /// A turn's runs that the page waits out.
  static const Set<RunView> running = {
    RunView.queued,
    RunView.stopping,
    RunView.thinking,
    RunView.tool,
    RunView.waking,
  };

  /// Stops the drafts kept for an update going with the store's.
  late final VoidCallback stopForgetting;

  @override
  void initState() {
    super.initState();
    this.stopForgetting = this.widget.store.onForget(
      (_) => this.widget.updater.forgetDrafts(),
    );
    this.quiet = Timer(UpdateGate.quietTime, this.onChange);
    this.changes.addListener(this.onChange);
    // Every key and pointer event the app gets, wherever it goes.
    HardwareKeyboard.instance.addHandler(this.onKey);
    GestureBinding.instance.pointerRouter.addGlobalRoute(this.onPointer);
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(this.onKey);
    GestureBinding.instance.pointerRouter.removeGlobalRoute(this.onPointer);
    this.changes.removeListener(this.onChange);
    this.stopForgetting();
    this.quiet.cancel();
    this.later?.cancel();
    super.dispose();
  }

  /// Installs the update, which restarts the app. The incognito chats end
  /// first, as the page said they do, so the quit asks nothing of them.
  Future<void> restart() async {
    await this.widget.store.endIncognito();
    await this.widget.updater.install(this.widget.store.draftsToCarry);
  }

  bool shows() =>
      !quitQuestionOf(this.widget.store).value &&
      this.widget.updater.state.value is UpdateReady &&
      this.later == null &&
      this.widget.store.session.value is! UpdateRequiredSessionView &&
      (this.showing ||
          (!this.quiet.isActive &&
              !editsOf(this.widget.store).atStake &&
              !this.widget.store.chats.value.any(
                (chat) => running.contains(chat.run),
              )));

  void onChange() {
    final shows = this.shows();
    // While it shows, what the restart loses may change too.
    if (shows || this.showing) this.setState(() => this.showing = shows);
  }

  bool onKey(KeyEvent _) {
    this.restartQuiet();
    // A key handled here would type nothing.
    return false;
  }

  void onPointer(PointerEvent _) => this.restartQuiet();

  void restartQuiet() {
    this.quiet.cancel();
    this.quiet = Timer(UpdateGate.quietTime, this.onChange);
  }

  void hideForADay() {
    this.later = Timer(const Duration(days: 1), () {
      this.later = null;
      this.onChange();
    });
    this.onChange();
  }

  @override
  Widget build(BuildContext context) => Stack(
    fit: StackFit.expand,
    children: [
      Visibility(
        visible: !this.showing,
        maintainState: true,
        child: this.widget.child,
      ),
      if (this.widget.updater.state.value case UpdateReady(
        :final version,
      ) when this.showing)
        UpdateReadyPage(
          version: version,
          loses: this.widget.store.hasIncognito
              ? incognitoLoss(this.widget.store)
              : null,
          onRestart: () => unawaited(this.restart()),
          onLater: this.hideForADay,
        ),
    ],
  );
}

class _Splash extends StatelessWidget {
  const _Splash();

  @override
  Widget build(BuildContext context) => const Scaffold(
    body: Center(child: LxLogo(size: Fonts.size700)),
  );
}
