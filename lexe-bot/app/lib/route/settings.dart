// Settings: the account's sign-in (its number, email, password and recovery
// code), what the user set about themselves, the agent, the homes,
// verification, this device's appearance, locking or signing out, and
// deleting the account, with a menu that goes to each section.

import 'dart:async' show StreamSubscription, unawaited;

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
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/connections.dart'
    show listed, sentence, showsConnections;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/models.dart' show hasPrices, modelChoices;
import 'package:lexe_bot/route/add_computer.dart' show openAddComputer;
import 'package:lexe_bot/route/credits.dart' show openCredits;
import 'package:lexe_bot/route/debug.dart' show openDebug;
import 'package:lexe_bot/route/delete_account.dart' show confirmDeleteAccount;
import 'package:lexe_bot/route/recovery_code.dart' show openReplaceRecoveryCode;
import 'package:lexe_bot/route/routines.dart' show openRoutines;
import 'package:lexe_bot/route/signed_out.dart' show confirmSignOut;
import 'package:lexe_bot/route/verification.dart' show openVerification;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/about.dart' show AboutYou;
import 'package:lexe_bot/widget/components.dart'
    show
        AccountNumber,
        Description,
        DoneNote,
        ErrorLine,
        ErrorMessage,
        ErrorMessageSection,
        LxRadioTile,
        PartHeading,
        PasswordField,
        PasswordVerdict,
        ScrollableSinglePageBody,
        Spinner,
        announce,
        bareAccountNumber,
        confirmForGood,
        copyText,
        dialogMargin,
        insetAppBar,
        openPage,
        smallOutlined;
import 'package:lexe_bot/widget/connections.dart' show HomeConnections;
import 'package:lexe_bot/widget/feedback.dart' show feedback, shareFeedback;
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
    show ModelChoice, ModelsCaption, openModelPrices, pricesItem;
import 'package:lexe_bot/widget/secrets.dart' show HomeSecrets;
import 'package:lexe_bot/widget/sync.dart' show erasesDeleted;

/// Opens settings: a page on a phone, a dialog on a wide screen, scrolled to
/// the home `homeOf`, to what the home `memoryOf` remembers, or
/// with `about` to what the user set about themselves, if given. Routines
/// and Debug close Settings before calling `onChat`.
Future<void> openSettings(
  BuildContext context,
  ClientStore store, {
  required ValueChanged<String?> onChat,
  String? homeOf,
  String? memoryOf,
  bool about = false,
}) => openPage(
  context,
  (inDialog) => SettingsPage(
    store: store,
    onChat: onChat,
    inDialog: inDialog,
    homeOf: homeOf,
    memoryOf: memoryOf,
    about: about,
  ),
);

class SettingsPage extends StatefulWidget {
  const SettingsPage({
    super.key,
    required this.store,
    required this.onChat,
    this.inDialog = false,
    this.homeOf,
    this.memoryOf,
    this.about = false,
  });

  final ClientStore store;

  /// Opens a chat by id, or New chat for null.
  final ValueChanged<String?> onChat;

  /// Shown in a dialog, which closes, rather than a page, which goes back.
  final bool inDialog;

  /// The home it opens scrolled to.
  final String? homeOf;

  /// The home whose memory it opens scrolled to.
  final String? memoryOf;

  /// Opens scrolled to what the user set about themselves.
  final bool about;

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  /// The places the menu of sections goes to, each while it is built.
  final Set<_PlaceState> places = {};

  /// The places, in the page's order.
  List<_PlaceState> get inOrder =>
      [...this.places]..sort((a, b) => a.top.compareTo(b.top));

  /// The page around `context`.
  static _SettingsPageState of(BuildContext context) =>
      context.findAncestorStateOfType<_SettingsPageState>()!;

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final inDialog = this.widget.inDialog;
    final p = LxPalette.of(context);
    final margin = inDialog ? dialogMargin : EdgeInsets.zero;
    return Scaffold(
      backgroundColor: inDialog ? p.surface : p.background,
      appBar: insetAppBar(
        AppBar(
          backgroundColor: inDialog ? p.surface : p.background,
          title: const Text("Settings"),
          automaticallyImplyLeading: false,
          leading: IconButton(
            tooltip: "Close",
            onPressed: () => Navigator.of(context).pop(),
            icon: Icon(inDialog ? LxIcons.close : LxIcons.back),
          ),
          actions: const [
            _SectionsMenu(),
            SizedBox(width: Space.s100),
          ],
        ),
        margin,
      ),
      body: ValueListenableBuilder(
        valueListenable: store.session,
        builder: (context, session, _) {
          // Locked or signed out, which the app's gate shows instead.
          if (session is! ReadySessionView) return const SizedBox.shrink();
          final account = session.account;
          return ScrollableSinglePageBody(
            // A dialog is as wide as its page may be.
            useFullWidth: inDialog,
            padding: EdgeInsets.only(
              bottom: MediaQuery.paddingOf(context).bottom,
            ),
            margin: margin,
            // So a home is built to scroll to, however far down.
            lazy: false,
            body: [
              const _Heading("Sign-in", LxIcons.login),
              const _PartHeading(
                "Account number",
                icon: LxIcons.account,
                first: true,
              ),
              ListTile(
                title: AccountNumber(account.number),
                trailing: IconButton(
                  tooltip: "Copy",
                  onPressed: () => copyText(
                    context,
                    bareAccountNumber(account.number),
                    what: "Account number",
                  ),
                  icon: const Icon(LxIcons.copy, size: 18),
                ),
              ),
              const _PartHeading("Email", icon: LxIcons.mail),
              EmailSetting(store: store, account: account),
              const _PartHeading("Password", icon: LxIcons.lock),
              Padding(
                padding: _partPadding,
                child: ChangePasswordForm(
                  store: store,
                  changing: account.changingPassword,
                ),
              ),
              const _PartHeading("Recovery code", icon: LxIcons.key),
              RecoveryCodeSetting(store: store, account: account),
              ValueListenableBuilder(
                valueListenable: store.settings,
                builder: (context, settings, _) => settings == null
                    ? const SizedBox.shrink()
                    : Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          const _Rule(),
                          AboutYou(
                            heading: const _Heading(
                              "About you",
                              LxIcons.person,
                            ),
                            about: settings.about,
                            dispatch: store.dispatch,
                            deviceZone: app_rs.localTimeZone(),
                            reveal: this.widget.about,
                          ),
                        ],
                      ),
              ),
              const _Rule(),
              const _Heading("Agent", LxIcons.agent),
              _AgentSettings(store: store, onChat: this.widget.onChat),
              const _Rule(),
              const _Heading("Homes", LxIcons.home),
              // What the page says of all the homes, as About you's intro.
              const Padding(
                padding: EdgeInsets.fromLTRB(
                  Space.s400,
                  0,
                  Space.s400,
                  Space.s200,
                ),
                child: Description(
                  "A home is where the agent runs: Cloud, or your own "
                  "computer with lexebot. New chats go to the home you "
                  "choose. To use your computer from this device, pair this "
                  "device with the computer.",
                ),
              ),
              ListenableBuilder(
                listenable: Listenable.merge([
                  store.homes,
                  store.credits,
                  store.settings,
                ]),
                builder: (context, _) => Column(
                  children: [
                    for (final home in store.homes.value)
                      Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: Space.s200,
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            _Place(
                              name: home.name,
                              icon: homeIcon(home),
                              under: true,
                              reveal: home.id == this.widget.homeOf,
                              child: HomeTile(
                                home: home,
                                credits: store.readCredit,
                                note: homeNote(home),
                                dispatch: store.dispatch,
                                onPair: () =>
                                    showPairDialog(context, store, home.id),
                                onCredits: () => openCredits(context, store),
                                onUpdate: () =>
                                    restartToUpdate(context, store, home.id),
                              ),
                            ),
                            if (home.disk case final disk?) DiskRow(disk: disk),
                            if (showsConnections(home))
                              HomeConnections(
                                home: home,
                                settings: store.settings.value,
                                dispatch: store.dispatch,
                                connect: store.connect,
                              ),
                            if (!removing(home))
                              HomeMemory(
                                home: home,
                                on: store.settings.value?.memory ?? true,
                                dispatch: store.dispatch,
                                erases: erasesDeleted(session),
                                reveal: home.id == this.widget.memoryOf,
                              ),
                            if (!removing(home))
                              HomeSecrets(
                                home: home,
                                credits: store.readCredit,
                                dispatch: store.dispatch,
                              ),
                            if (home.deletion != null && !removing(home))
                              // Under the tile's title.
                              Padding(
                                padding: const EdgeInsets.only(left: 36),
                                child: TextButton(
                                  onPressed: () => showRemoveHomeDialog(
                                    context,
                                    store,
                                    home.id,
                                  ),
                                  style: TextButton.styleFrom(
                                    foregroundColor: p.error,
                                    visualDensity: VisualDensity.compact,
                                  ),
                                  child: const Text("Remove this home"),
                                ),
                              ),
                          ],
                        ),
                      ),
                  ],
                ),
              ),
              ListTile(
                leading: const Icon(LxIcons.add),
                title: const Text("Add a computer"),
                onTap: () => openAddComputer(context, store),
              ),
              // Verification, a section of its own that its tile names, apart
              // from the homes.
              const _Rule(),
              _Place(
                name: "Verification",
                icon: LxIcons.shield,
                child: ListTile(
                  leading: const Icon(LxIcons.shield),
                  title: const Text("Verification"),
                  subtitle: const Description(
                    "What this device checked of the hosts",
                  ),
                  onTap: () => openVerification(context, store),
                ),
              ),
              const _Rule(),
              const _Heading("This device", LxIcons.monitor),
              const PartHeading("Appearance", first: true),
              const _AppearanceSetting(),
              const PartHeading("Copies of files"),
              _FileCacheSetting(
                cache: account.fileCache,
                dispatch: store.dispatch,
              ),
              // Share feedback, on a phone, which has no left bar for it, and
              // Lock and Sign out, apart from the choices above, which are
              // the device's own.
              const _Rule(),
              if (store.sendFeedback case final send? when !inDialog)
                ListTile(
                  leading: const Icon(LxIcons.feedback),
                  title: Text(feedback.action),
                  onTap: () => shareFeedback(context, send),
                ),
              ListTile(
                leading: const Icon(LxIcons.lock),
                title: const Text("Lock"),
                subtitle: const Description(
                  "Keeps the account on this device, locked until you enter "
                  "your password",
                ),
                onTap: () {
                  Navigator.of(context).pop();
                  store.dispatch(const rs.LockIntent());
                },
              ),
              ListTile(
                leading: Icon(LxIcons.logout, color: p.error),
                title: Text("Sign out", style: TextStyle(color: p.error)),
                subtitle: const Description(
                  "Removes the account from this device",
                ),
                onTap: () => confirmSignOut(context, store),
              ),
              // Apple requires deleting the account to be findable in the
              // app, so it stays here, last and apart from the rest, not
              // behind a menu.
              const _Rule(),
              _Place(
                name: "Delete account",
                icon: LxIcons.delete,
                child: ListTile(
                  leading: Icon(LxIcons.delete, color: p.error),
                  title: Text(
                    "Delete account",
                    style: TextStyle(color: p.error),
                  ),
                  onTap: () => confirmDeleteAccount(context, store),
                ),
              ),
              ValueListenableBuilder(
                valueListenable: store.settings,
                builder: (context, settings, _) => settings == null
                    ? const SizedBox.shrink()
                    : Padding(
                        padding: const EdgeInsets.fromLTRB(
                          Space.s400,
                          Space.s300,
                          Space.s400,
                          0,
                        ),
                        child: Align(
                          alignment: AlignmentDirectional.centerStart,
                          child: FiveTaps(
                            onFive: () => openDebug(
                              context,
                              store,
                              onNewChat: () {
                                // Keep the chat route if it opened Settings.
                                Navigator.of(context).pop();
                                this.widget.onChat(null);
                              },
                            ),
                            child: Text(
                              settings.version,
                              style: Fonts.fontUI.copyWith(
                                color: p.fgSecondary,
                                fontSize: Fonts.size200,
                              ),
                            ),
                          ),
                        ),
                      ),
              ),
              const SizedBox(height: Space.s600),
            ],
          );
        },
      ),
    );
  }
}

/// The rule between two of the page's sections, from edge to edge of their
/// text.
class _Rule extends StatelessWidget {
  const _Rule();

  @override
  Widget build(BuildContext context) => Divider(
    height: Space.s600,
    indent: Space.s400,
    endIndent: Space.s400,
    color: LxPalette.of(context).border,
  );
}

/// The heading of the section `name`, which the menu of sections lists by
/// `icon`: the strongest text of its section, above its parts' titles.
class _Heading extends StatelessWidget {
  const _Heading(this.name, this.icon);

  final String name;
  final IconData icon;

  @override
  Widget build(BuildContext context) => _Place(
    name: this.name,
    icon: this.icon,
    child: Semantics(
      header: true,
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: Space.s400,
          vertical: Space.s200,
        ),
        child: Text(
          this.name,
          style: Fonts.fontUI.copyWith(
            color: LxPalette.of(context).foreground,
            fontSize: Fonts.size400,
            fontVariations: [Fonts.weightSemiBold],
          ),
        ),
      ),
    ),
  );
}

/// The title of a part of a section, as Sign-in's "Password", which the
/// menu of sections lists under the section by `icon`.
class _PartHeading extends StatelessWidget {
  const _PartHeading(this.name, {required this.icon, this.first = false});

  final String name;
  final IconData icon;

  /// First in its section.
  final bool first;

  @override
  Widget build(BuildContext context) => _Place(
    name: this.name,
    icon: this.icon,
    under: true,
    child: PartHeading(this.name, first: this.first),
  );
}

/// Around a part's text and buttons, under its title, with room before what
/// follows, as a tile has of its own.
const EdgeInsets _partPadding = EdgeInsets.fromLTRB(
  Space.s400,
  Space.s100,
  Space.s400,
  Space.s300,
);

/// What a part's choices do, under them, with room before what follows.
class _PartHint extends StatelessWidget {
  const _PartHint(this.hint);

  final String hint;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Space.s400, 0, Space.s400, Space.s300),
    child: Description(this.hint),
  );
}

/// Where the menu of sections goes: `child`, which it lists as `name` by
/// `icon`.
class _Place extends StatefulWidget {
  const _Place({
    required this.name,
    required this.icon,
    this.under = false,
    this.reveal = false,
    required this.child,
  });

  final String name;
  final IconData icon;

  /// A part of a section, or a home's tile, which the menu lists under the
  /// section.
  final bool under;

  /// Goes here once built, as Settings opened at it.
  final bool reveal;

  final Widget child;

  @override
  State<_Place> createState() => _PlaceState();
}

class _PlaceState extends State<_Place> {
  /// The page's places, this one among them while it is built.
  late final Set<_PlaceState> places;

  /// Out of Tab's order: Tab goes on from here once the menu comes here.
  final FocusNode focus = FocusNode(skipTraversal: true);

  @override
  void initState() {
    super.initState();
    this.places = _SettingsPageState.of(this.context).places..add(this);
    if (!this.widget.reveal) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) unawaited(this.go());
    });
  }

  @override
  void dispose() {
    this.places.remove(this);
    this.focus.dispose();
    super.dispose();
  }

  /// How far down the window it is.
  double get top => (this.context.findRenderObject()! as RenderBox)
      .localToGlobal(Offset.zero)
      .dy;

  /// Scrolls the page until this is at its top, or as far as the page
  /// goes, smoothly unless the device asks for less motion, and moves the
  /// focus here, for the keyboard and a screen reader to go on from here.
  Future<void> go() async {
    this.focus.requestFocus();
    final still = MediaQuery.disableAnimationsOf(this.context);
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

/// The app bar's menu of the page's sections, with Sign-in's parts and each
/// home under theirs, which goes to the one picked.
class _SectionsMenu extends StatelessWidget {
  const _SectionsMenu();

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    const iconSize = 18.0;
    return PopupMenuButton<_PlaceState>(
      tooltip: "Sections",
      icon: const Icon(LxIcons.menu),
      position: PopupMenuPosition.under,
      onSelected: (place) => unawaited(place.go()),
      itemBuilder: (context) => [
        for (final place in _SettingsPageState.of(context).inOrder)
          PopupMenuItem(
            value: place,
            // A part's or a home's icon under its section's name.
            padding: EdgeInsets.only(
              left: place.widget.under
                  ? Space.s300 + iconSize + Space.s300
                  : Space.s300,
              right: Space.s300,
            ),
            child: Row(
              children: [
                Icon(place.widget.icon, size: iconSize, color: p.fgSecondary),
                const SizedBox(width: Space.s300),
                Flexible(
                  child: Text(
                    place.widget.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

/// The recovery code's part of Settings, under its title: why to replace it,
/// the button that replaces it, or makes an account's first
/// (`no_recovery_code`), and a note once lexe.bot took the new one.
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
      padding: _partPadding,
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
            style: smallOutlined(),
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
    return RadioGroup<ThemeMode>(
      groupValue: appearance.value,
      onChanged: (mode) => appearance.choose(mode ?? ThemeMode.system),
      child: const Column(
        children: [
          LxRadioTile(value: ThemeMode.system, title: Text("System")),
          LxRadioTile(value: ThemeMode.light, title: Text("Light")),
          LxRadioTile(value: ThemeMode.dark, title: Text("Dark")),
        ],
      ),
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
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        RadioGroup<rs.FileCache>(
          groupValue: this.cache,
          onChanged: (size) {
            if (size != null) this.dispatch(rs.SetFileCacheIntent(size: size));
          },
          child: const Column(
            children: [
              LxRadioTile(value: rs.FileCache.off, title: Text("Off")),
              LxRadioTile(value: rs.FileCache.mb100, title: Text("100 MB")),
              LxRadioTile(value: rs.FileCache.mb500, title: Text("500 MB")),
              LxRadioTile(value: rs.FileCache.gb1, title: Text("1 GB")),
            ],
          ),
        ),
        const _PartHint(
          "Files you open on Cloud stay on this device, so that they open "
          "while Cloud sleeps. When the copies run out of room, the files "
          "opened longest ago are removed first.",
        ),
      ],
    );
  }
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

    // The tile's own padding, for what is under it.
    const inset = EdgeInsets.symmetric(horizontal: Space.s400);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ListTile(title: Text(current ?? "None")),
        if (account.emailRefused)
          Padding(
            padding: inset.copyWith(bottom: Space.s200),
            child: Description(
              "Mail to this address isn't getting through. Change the "
              "address, or notices and a reset link won't reach you.",
              color: p.warning,
            ),
          ),
        if (current != null && !this.editing)
          const Padding(
            padding: inset,
            child: Description(
              "You sign in with this email. Each sign-in with the email "
              "takes a code from your inbox.",
            ),
          ),
        Padding(
          padding: inset.copyWith(top: Space.s300, bottom: Space.s300),
          child: switch ((this.editing, busy)) {
            (true, _) => this.form(change),
            (false, true) => const Align(
              alignment: Alignment.centerLeft,
              child: Spinner(size: 16),
            ),
            (false, false) => Wrap(
              spacing: Space.s200,
              runSpacing: Space.s200,
              children: [
                OutlinedButton(
                  onPressed: this.open,
                  style: smallOutlined(),
                  child: Text(current == null ? "Add" : "Change"),
                ),
                if (current != null)
                  OutlinedButton(
                    onPressed: this.remove,
                    style: smallOutlined(),
                    child: const Text("Remove"),
                  ),
              ],
            ),
          },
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
          style: Fonts.fontUI.copyWith(fontVariations: [Fonts.weightSemiBold]),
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
          child: AlertDialog(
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

/// What the account's homes follow: the default model, which calls wait for
/// approval, whether mail and invites do, whether they may work with nobody
/// present, and whether new chats start with what the agent remembers.
class _AgentSettings extends StatelessWidget {
  const _AgentSettings({required this.store, required this.onChat});

  final ClientStore store;

  /// Opens a chat, from the routines.
  final ValueChanged<String> onChat;

  @override
  Widget build(BuildContext context) {
    final store = this.store;
    return ListenableBuilder(
      listenable: Listenable.merge([
        store.settings,
        store.models,
        store.homes,
        store.credits,
      ]),
      builder: (context, _) {
        final settings = store.settings.value;
        if (settings == null) return const SizedBox.shrink();
        final toWake = _depositWake(
          settings,
          store.homes.value,
          store.readCredit,
        );
        final asking = stillAsking(store.homes.value);
        final away = depositLines(settings, wake: toWake?.label);
        final send = settings.send;
        final models = store.models.value;
        // The model new chats run on: the setting's while the server lists
        // it, else the default. None before the models come.
        final model = models.any((listed) => listed.id == settings.model)
            ? settings.model
            : models.where((listed) => listed.default_).firstOrNull?.id;
        // The rows under "Last used". The closed menu shows the chosen row's
        // name alone.
        final choices = modelChoices(models, model);
        // "Last used" until the user fixes a model, then the model new chats
        // run on, as on the web. With none, the closed menu is blank.
        final chosen = settings.modelFixed ? model : _lastUsedValue;
        // "Last used"'s row, and its name on the closed menu.
        const lastUsed = Text("Last used");
        const modelTitle = "Model for new chats";
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            // The menu under its title, where a model's long name fits.
            const PartHeading(modelTitle, first: true),
            ListTile(
              // One node, which a screen reader calls by the title.
              title: MergeSemantics(
                child: Semantics(
                  label: modelTitle,
                  child: DropdownButton<String>(
                    value: chosen,
                    isExpanded: true,
                    // As tall as the caption needs.
                    itemHeight: null,
                    underline: const SizedBox.shrink(),
                    onChanged: (value) {
                      if (value == _pricesValue) {
                        openModelPrices(context, models);
                      } else if (value == _lastUsedValue) {
                        store.setSettings(modelFixed: false);
                      } else {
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
                            ModelsCaption(),
                            SizedBox(height: Space.s300),
                            Divider(),
                          ],
                        ),
                      ),
                      const DropdownMenuItem(
                        value: _lastUsedValue,
                        child: lastUsed,
                      ),
                      for (final choice in choices)
                        DropdownMenuItem(
                          value: choice.id,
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
              ),
            ),
            // Before the agent changes things, it asks or goes ahead, but a
            // machine home without a sandbox still asks for some tools.
            const PartHeading("Before the agent changes things"),
            RadioGroup<ApprovalMode>(
              groupValue: settings.mode,
              onChanged: (mode) => store.setSettings(mode: mode),
              child: Column(
                children: [
                  const LxRadioTile(
                    value: ApprovalMode.ask,
                    title: Text("Ask me first"),
                  ),
                  LxRadioTile(
                    value: ApprovalMode.auto,
                    title: const Text("Go ahead without asking"),
                    subtitle: switch (settings.mode) {
                      ApprovalMode.auto when asking.isNotEmpty => Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          for (final line in asking)
                            Padding(
                              padding: const EdgeInsets.only(top: Space.s100),
                              child: Description(line),
                            ),
                        ],
                      ),
                      _ => null,
                    },
                  ),
                ],
              ),
            ),
            // A mail sent can't be taken back, so going ahead asks first.
            PartHeading(send.label),
            RadioGroup<SendMode>(
              groupValue: send.mode,
              onChanged: (mode) async {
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
              child: const Column(
                children: [
                  LxRadioTile(value: SendMode.ask, title: Text("Ask me first")),
                  LxRadioTile(
                    value: SendMode.auto,
                    title: Text("Go ahead without asking"),
                  ),
                ],
              ),
            ),
            _PartHint(send.detail),
            // What lexe.cloud holds of the cloud home, which nothing here
            // changes.
            if (away.isNotEmpty) ...[
              const PartHeading("While you're away"),
              Padding(
                padding: _partPadding,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: Space.s200,
                      children: [for (final line in away) Description(line)],
                    ),
                    if (toWake != null) ...[
                      const SizedBox(height: Space.s300),
                      OutlinedButton(
                        onPressed: () =>
                            store.dispatch(rs.WakeIntent(home: toWake.home.id)),
                        style: smallOutlined(),
                        child: Text(toWake.label),
                      ),
                    ],
                  ],
                ),
              ),
            ],
            const PartHeading("Memory"),
            SwitchListTile.adaptive(
              title: const Text("Remember across chats"),
              subtitle: const Description(
                "When this setting is off, new chats start without the "
                "memory, and your agent adds nothing to the memory. The "
                "memory stays until you clear it.",
              ),
              value: settings.memory,
              onChanged: (memory) => store.setSettings(memory: memory),
            ),
            // A way to another page, not part of "Memory": as far from it as a
            // part's title would be.
            const SizedBox(height: Space.s300),
            ListTile(
              title: const Text("Your routines"),
              subtitle: const Description(
                "Prompts your homes run on a schedule",
              ),
              trailing: const Icon(LxIcons.chevronRight),
              onTap: () => openRoutines(context, store, onChat: this.onChat),
            ),
          ],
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

/// The line under a home's row: a machine home's sandbox, or what became of
/// the cloud home's computer.
String? homeNote(HomeView home) =>
    sandboxLine(home) ?? computerDeleted(home) ?? newComputer(home);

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
            style: smallOutlined(),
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
