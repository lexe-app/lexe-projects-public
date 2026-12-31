// Settings: the account (its number, email, password and recovery code, what
// the user set about themselves, and deleting it), the agent, the homes, this
// device's appearance, locking or signing out, and verification: where there
// is room, a page for each section beside a navbar, else one page of them all,
// with a menu that goes to each.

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
import 'package:flutter/rendering.dart' show PipelineOwner, RenderProxyBox;
import 'package:flutter/semantics.dart' show FocusSemanticEvent;
import 'package:flutter/services.dart'
    show HardwareKeyboard, KeyEvent, LogicalKeyboardKey;
import 'package:lexe_bot/about.dart' show city;
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/connections.dart'
    show listed, sentence, showsConnections;
import 'package:lexe_bot/connectors.dart' show toolCount, updateLine;
import 'package:lexe_bot/credits_simple.dart' show creditNumber;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/models.dart'
    show hasPrices, modelChoices, modelsCaption;
import 'package:lexe_bot/privacy.dart' show privacyModels, unlockedChoice;
import 'package:lexe_bot/route/add_computer.dart'
    show AddComputerPage, openAddComputer;
import 'package:lexe_bot/route/credits.dart' show CreditsPage, openCredits;
import 'package:lexe_bot/route/debug.dart' show openDebug;
import 'package:lexe_bot/route/delete_account.dart' show confirmDeleteAccount;
import 'package:lexe_bot/route/recovery_code.dart' show openReplaceRecoveryCode;
import 'package:lexe_bot/route/routines.dart'
    show RoutinesContent, editRoutine, openRoutines;
import 'package:lexe_bot/route/signed_out.dart' show confirmSignOut;
import 'package:lexe_bot/route/verification.dart'
    show VerificationPage, verificationIntro, verificationParts;
import 'package:lexe_bot/store.dart' show ClientStore, SendFeedback;
import 'package:lexe_bot/style.dart'
    show Fonts, LxBreakpoints, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/about.dart' show AboutFields, AboutYou;
import 'package:lexe_bot/widget/components.dart'
    show
        AccountNumber,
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
        ScrollableSinglePageBody,
        Spinner,
        announce,
        bareAccountNumber,
        cardPadding,
        confirmForGood,
        copyText,
        dialogMargin,
        insetAppBar,
        isDesktop,
        openPage,
        smallButton,
        smallOutlined;
import 'package:lexe_bot/widget/connections.dart' show HomeConnections;
import 'package:lexe_bot/widget/effort.dart' show EffortPicker;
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
    show ModelChoice, openModelPrices, pricesItem;
import 'package:lexe_bot/widget/panes.dart'
    show CardStyle, CardTitle, Section, SectionPanes, Subsection, panesWidth;
import 'package:lexe_bot/widget/pick_menu.dart' show PickCaption, PickWaits;
import 'package:lexe_bot/widget/secrets.dart' show HomeSecrets;
import 'package:lexe_bot/widget/shared_link.dart' show CopyLink;
import 'package:lexe_bot/widget/sync.dart' show erasesEntries;

part 'settings_overview.dart';
part 'settings_details.dart';

const _homeUnavailable = "Home unavailable";
const _loadingSettings = "Loading settings";
const _outsideTeeReaders =
    "The model’s host can read the chat when it runs outside a TEE.";

/// The narrowest window that has room for Settings' two panes, with a
/// dialog's margins around them. A narrower one has one page of all the
/// sections.
const double _panesWindow = panesWidth + 2 * 40;

/// Whether the legacy Settings dialog has room for its two panes.
bool _fitsPanes(BuildContext context) =>
    MediaQuery.sizeOf(context).width >= _panesWindow;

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

// TODO(ai): Remove once the app shows the Settings overview.
class SettingsPage extends StatefulWidget {
  const SettingsPage({
    super.key,
    required this.store,
    required this.onChat,
    this.inDialog = false,
    this.homeOf,
    this.memoryOf,
    this.sharedLinks = false,
    this.about = false,
    this.verification = false,
    this.privacy = false,
    this.email = false,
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

  /// Opens at the account's shared links.
  final bool sharedLinks;

  /// Opens scrolled to what the user set about themselves.
  final bool about;

  /// Opens at Verification, in the two panes.
  final bool verification;

  /// Opens at the account privacy switch.
  final bool privacy;

  /// Opens at the account email setting.
  final bool email;

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  /// The places the menu of sections lists, each while it is built.
  final Set<_PlaceState> sections = {};

  /// Those places, in the page's order.
  List<_PlaceState> get inOrder =>
      [...this.sections]..sort((a, b) => a.top.compareTo(b.top));

  /// The page around `context`.
  static _SettingsPageState of(BuildContext context) =>
      context.findAncestorStateOfType<_SettingsPageState>()!;

  /// The section that the two panes show, by its place among them.
  late int chosen = switch (this.widget) {
    SettingsPage(verification: true) => 4,
    SettingsPage(privacy: true) => 1,
    SettingsPage(homeOf: _?) || SettingsPage(memoryOf: _?) => 2,
    _ => 0,
  };

  /// What each subsection holds, by its id, so that a window that grows or
  /// shrinks past the two panes' width keeps what the user typed.
  final Map<String, GlobalKey> held = {};

  /// Whether it has been shown, and so has gone where it was opened at, and
  /// whether that was in the two panes.
  bool shown = false;
  bool paned = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => this.shown = true);
  }

  Widget hold(Subsection part) => KeyedSubtree(
    key: this.held.putIfAbsent(part.id, GlobalKey.new),
    child: _Carried(child: part.child),
  );

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final inDialog = this.widget.inDialog;
    final panes = inDialog && _fitsPanes(context);
    final p = LxPalette.of(context);
    final margin = inDialog ? dialogMargin : EdgeInsets.zero;
    return Scaffold(
      backgroundColor: inDialog ? p.surface : p.background,
      // The two panes have their own.
      appBar: panes
          ? null
          : insetAppBar(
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
      body: ListenableBuilder(
        listenable: Listenable.merge([
          store.session,
          store.settings,
          store.models,
          store.homes,
          store.credits,
        ]),
        builder: (context, _) {
          final session = store.session.value;
          // Locked or signed out, which the app's gate shows instead.
          if (session is! ReadySessionView) return const SizedBox.shrink();
          final sections = this.content(session, panes: panes);
          final version = _Version(
            store: store,
            size: panes ? Fonts.size100 : Fonts.size200,
            onFive: this.debug,
          );
          if (panes) {
            this.paned = true;
            return SectionPanes(
              sections: sections,
              chosen: this.chosen,
              onChoose: (section) => this.setState(() => this.chosen = section),
              hold: this.hold,
              target: switch (this.widget) {
                _ when this.shown => null,
                SettingsPage(:final homeOf?) => _homeId(homeOf),
                SettingsPage(sharedLinks: true) => _sharedLinksId,
                SettingsPage(about: true) => _aboutId,
                SettingsPage(privacy: true) => _privacyId,
                SettingsPage(email: true) => _emailId,
                _ => null,
              },
              version: version,
            );
          }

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
              // Verification has a page of its own, which its tile opens.
              for (final (i, section) in sections.take(4).indexed) ...[
                if (i > 0) const _Rule(),
                _Heading(section.name, section.icon),
                if (section.intro case final intro?)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(
                      Space.s400,
                      0,
                      Space.s400,
                      Space.s200,
                    ),
                    child: Description(intro),
                  ),
                for (final (i, part) in section.subsections.indexed) ...[
                  if (part.title case final title? when part.headed)
                    PartHeading(title, first: i == 0),
                  this.hold(part),
                ],
                ?section.foot,
              ],
              const _Rule(),
              _Place(
                entry: (name: "Verification", icon: LxIcons.shield),
                child: ListTile(
                  leading: const Icon(LxIcons.shield),
                  title: const Text("Verification"),
                  subtitle: const Description(
                    "What this device checked of the hosts",
                  ),
                  onTap: () => openPage(
                    context,
                    (inDialog) =>
                        VerificationPage(store: store, inDialog: inDialog),
                  ),
                ),
              ),
              if (store.settings.value != null)
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    Space.s400,
                    Space.s300,
                    Space.s400,
                    0,
                  ),
                  child: Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: version,
                  ),
                ),
              const SizedBox(height: Space.s600),
            ],
          );
        },
      ),
    );
  }

  /// Opens Debug, which may outlast the layout it was opened from.
  void debug() => openDebug(
    this.context,
    this.widget.store,
    onNewChat: () {
      // Keep the chat route if it opened Settings.
      Navigator.of(this.context).pop();
      this.widget.onChat(null);
    },
  );

  /// The five sections, which both layouts show.
  List<Section> content(ReadySessionView session, {required bool panes}) => [
    this.account(session.account, panes: panes),
    Section(
      name: "Agent",
      icon: LxIcons.agent,
      subsections: this.agent(this.widget.store.settings.value, panes: panes),
    ),
    this.homes(session, panes: panes),
    this.device(session.account),
    Section(
      name: "Verification",
      icon: LxIcons.shield,
      intro: verificationIntro,
      subsections: [
        // Its page in the narrow layout reads the settings itself.
        if (this.widget.store.settings.value case final settings? when panes)
          for (final (i, part) in verificationParts(
            settings.verification,
          ).indexed)
            Subsection(
              id: "verification: ${part.title}",
              title: part.title,
              style: i == 0 ? CardStyle.titled : CardStyle.joined,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: Space.s200,
                children: part.lines,
              ),
            ),
      ],
    ),
  ];

  Section account(AccountView account, {required bool panes}) {
    final store = this.widget.store;
    final settings = store.settings.value;
    return Section(
      name: "Account",
      icon: LxIcons.person,
      subsections: [
        Subsection(
          id: "number",
          title: "Account number",
          style: CardStyle.beside,
          child: _AccountNumberSetting(account.number),
        ),
        Subsection(
          id: _emailId,
          title: "Email",
          child: _Place(
            reveal: this.widget.email && !panes && !this.shown,
            child: EmailSetting(store: store, account: account),
          ),
        ),
        Subsection(
          id: "password",
          title: "Password",
          child: Builder(
            builder: (context) => Padding(
              padding: InCard.margin(context, _partPadding),
              child: ChangePasswordForm(
                store: store,
                changing: account.changingPassword,
              ),
            ),
          ),
        ),
        Subsection(
          id: "recovery",
          title: "Recovery code",
          child: RecoveryCodeSetting(store: store, account: account),
        ),
        if (settings != null)
          Subsection(
            id: _aboutId,
            title: "About you",
            // It writes its own.
            headed: false,
            child: AboutYou(
              about: settings.about,
              dispatch: store.dispatch,
              deviceZone: app_rs.localTimeZone(),
              reveal: this.widget.about && !panes,
            ),
          ),
        if (account.shares.isNotEmpty ||
            store.homes.value.any((home) => home.sharesFiles))
          Subsection(
            id: _sharedLinksId,
            title: "Shared links",
            headed: false,
            child: _Place(
              reveal: this.widget.sharedLinks && !panes && !this.shown,
              child: _SharedLinks(store: store, shares: account.shares),
            ),
          ),
      ],
      // Apple requires deleting the account to be findable in the app, so it
      // is here on the page, at the foot of Account, not behind a menu.
      foot: panes
          ? _DeleteButton(
              onPressed: () => confirmDeleteAccount(this.context, store),
            )
          : _DeleteTile(onTap: () => confirmDeleteAccount(this.context, store)),
    );
  }

  /// What the account's homes follow: the default model, which calls wait for
  /// approval, whether mail and invites do, whether they may work with nobody
  /// present, and whether new chats start with what the agent remembers. None
  /// before the settings come.
  List<Subsection> agent(SettingsView? settings, {required bool panes}) {
    if (settings == null) return const [];
    final store = this.widget.store;
    final homes = store.homes.value;
    final toWake = _depositWake(settings, homes, store.readCredit);
    final away = depositLines(settings, wake: toWake?.label);
    // The levels of the model that new chats run on.
    final efforts = store.effortsOf(
      store.unlockedDefault ?? store.defaultModel,
      null,
    );
    return [
      if (store.privacyControls case final prefs?)
        Subsection(
          id: _privacyId,
          title: "Privacy",
          child: _Place(
            reveal: this.widget.privacy && !panes && !this.shown,
            child: _PrivacySettings(
              store: store,
              prefs: prefs,
              memory: settings.memory,
            ),
          ),
        )
      else
        Subsection(
          id: "model",
          title: _modelTitle,
          child: _ModelSetting(store: store, settings: settings),
        ),
      if (efforts.isNotEmpty)
        Subsection(
          id: "effort",
          title: _effortTitle,
          child: _EffortSetting(
            settings: settings,
            efforts: efforts,
            waits: store.effortWaits(null),
            dispatch: store.dispatch,
          ),
        ),
      Subsection(
        id: "approvals",
        title: "Approvals",
        // Its two settings have titles of their own.
        headed: false,
        child: _ApprovalSettings(
          store: store,
          settings: settings,
          asking: stillAsking(homes),
        ),
      ),
      // What lexe.cloud holds of the cloud home, which nothing here changes.
      if (away.isNotEmpty)
        Subsection(
          id: "away",
          title: "While you're away",
          child: _Away(
            lines: away,
            wake: toWake?.label,
            onWake: () => store.dispatch(rs.WakeIntent(home: toWake!.home.id)),
          ),
        ),
      Subsection(
        id: "memory",
        title: "Memory",
        child: _MemorySwitch(store: store, settings: settings),
      ),
      Subsection(
        id: "routines",
        title: null,
        style: CardStyle.filled,
        child: _RoutinesTile(
          onTap: () =>
              openRoutines(this.context, store, onChat: this.widget.onChat),
        ),
      ),
    ];
  }

  Section homes(ReadySessionView session, {required bool panes}) {
    final store = this.widget.store;
    return Section(
      name: "Homes",
      icon: LxIcons.home,
      intro:
          "A home is where the agent runs: Cloud, or your own computer with "
          "lexebot. New chats go to the home you choose. To use your computer "
          "from this device, pair this device with the computer.",
      subsections: [
        for (final home in store.homes.value)
          Subsection(
            id: _homeId(home.id),
            title: home.name,
            style: CardStyle.filled,
            // Its tile has its name.
            headed: false,
            child: _HomeSetting(
              key: ValueKey(store.connectionKey(home.id)),
              home: home,
              store: store,
              erases: erasesEntries(session),
              reveal: home.id == this.widget.homeOf && !this.paned,
              revealMemory: home.id == this.widget.memoryOf,
            ),
          ),
      ],
      foot: panes
          ? OutlinedButton.icon(
              onPressed: () => openAddComputer(this.context, store),
              style: _footButton,
              icon: const Icon(LxIcons.add, size: 18),
              label: const Text(_addComputer),
            )
          : ListTile(
              leading: const Icon(LxIcons.add),
              title: const Text(_addComputer),
              onTap: () => openAddComputer(this.context, store),
            ),
    );
  }

  Section device(AccountView account) {
    final store = this.widget.store;
    return Section(
      name: "This device",
      icon: LxIcons.monitor,
      subsections: [
        const Subsection(
          id: "appearance",
          title: "Appearance",
          child: _AppearanceSetting(),
        ),
        Subsection(
          id: "kept-files",
          title: "Files kept on this device",
          child: _FileCacheSetting(
            cache: account.fileCache,
            dispatch: store.dispatch,
          ),
        ),
        Subsection(
          id: "leave",
          title: "Lock and sign out",
          // A rule sets it apart there.
          headed: false,
          child: _Leave(
            // Share feedback, on a phone, which has no left bar for it.
            sendFeedback: this.widget.inDialog ? null : store.sendFeedback,
            onLock: () {
              Navigator.of(this.context).pop();
              store.dispatch(const rs.LockIntent());
            },
            onSignOut: () => confirmSignOut(this.context, store),
          ),
        ),
      ],
    );
  }
}

const String _aboutId = "about";
const String _addComputer = "Add a computer";
const String _deleteAccount = "Delete account";

/// A subsection as the page carries it from one of its layouts to the other,
/// its semantics built afresh in each.
class _Carried extends SingleChildRenderObjectWidget {
  const _Carried({super.child});

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderCarried();
}

class _RenderCarried extends RenderProxyBox {
  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    // Flutter 3.44.9 keeps a render object's cached semantics through a move
    // by a GlobalKey, its parent in the semantics tree among them. The next
    // frame then rebuilds the scroll view of the layout that was replaced,
    // which takes the moved nodes from the new one's, and a screen reader's
    // tree breaks. So each attach clears them, and the new layout builds them
    // afresh.
    //
    // TODO(ai): Remove once Flutter rebuilds a moved subtree's semantics
    // itself. Without it, settings_panes_test's "a window that narrows to one
    // page and widens again keeps what the user typed in each of a home's
    // blocks, a button among them" fails.
    this.clearSemantics();
  }
}

/// The id of the subsection of the home `home`.
String _homeId(String home) => "home: $home";

/// A button under a section's cards.
final ButtonStyle _footButton = OutlinedButton.styleFrom(
  minimumSize: const Size(0, 40),
  padding: const EdgeInsets.symmetric(horizontal: Space.s400),
  textStyle: Fonts.fontButton.copyWith(fontSize: Fonts.size200),
);

class _DeleteButton extends StatelessWidget {
  const _DeleteButton({required this.onPressed});

  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => OutlinedButton(
    onPressed: this.onPressed,
    style: _footButton.copyWith(
      foregroundColor: WidgetStatePropertyAll(LxPalette.of(context).error),
    ),
    child: const Text(_deleteAccount),
  );
}

/// The row that deletes the account, under a rule, which sets it apart from
/// About you's choices.
class _DeleteTile extends StatelessWidget {
  const _DeleteTile({required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final error = LxPalette.of(context).error;
    return Column(
      children: [
        const _Rule(),
        ListTile(
          leading: Icon(LxIcons.delete, color: error),
          title: Text(_deleteAccount, style: TextStyle(color: error)),
          onTap: this.onTap,
        ),
      ],
    );
  }
}

/// The app's version, once the settings come, with `onFive` on five taps.
class _Version extends StatelessWidget {
  const _Version({
    required this.store,
    required this.size,
    required this.onFive,
  });

  final ClientStore store;
  final double size;
  final VoidCallback onFive;

  @override
  Widget build(BuildContext context) {
    final settings = this.store.settings.value;
    if (settings == null) return const SizedBox.shrink();
    return FiveTaps(
      onFive: this.onFive,
      child: Text(
        settings.version,
        style: Fonts.fontUI.copyWith(
          color: LxPalette.of(context).fgSecondary,
          fontSize: this.size,
        ),
      ),
    );
  }
}

const String _sharedLinksId = "shared-links";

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
      if (!InCard.of(context)) const PartHeading("Shared links"),
      Padding(
        padding: InCard.margin(context, _partPadding),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s400,
          children: [
            if (this.shares.isEmpty)
              const Description(
                "In Files, open a file’s menu and choose Share.",
              ),
            for (final share in this.shares) this.row(context, share),
          ],
        ),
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

/// The account's number, with "Copy": a row, or in a card, at the right of
/// its title.
class _AccountNumberSetting extends StatelessWidget {
  const _AccountNumberSetting(this.number);

  final String number;

  @override
  Widget build(BuildContext context) {
    final inCard = InCard.of(context);
    final copy = IconButton(
      tooltip: "Copy",
      onPressed: () => copyText(
        context,
        bareAccountNumber(this.number),
        what: "Account number",
      ),
      padding: inCard ? EdgeInsets.zero : null,
      constraints: inCard
          ? const BoxConstraints.tightFor(width: 32, height: 32)
          : null,
      style: inCard
          ? IconButton.styleFrom(
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            )
          : null,
      // As a row colors what is at its end.
      color: inCard ? LxPalette.of(context).fgSecondary : null,
      icon: const Icon(LxIcons.copy, size: 18),
    );
    if (!inCard) {
      return ListTile(title: AccountNumber(this.number), trailing: copy);
    }
    return Row(
      mainAxisAlignment: MainAxisAlignment.end,
      children: [
        Flexible(
          child: AccountNumber(
            this.number,
            style: Fonts.fontUI.copyWith(
              color: LxPalette.of(context).foreground,
              fontSize: Fonts.size200,
            ),
          ),
        ),
        // 20 to the icon, with the 3 that the number keeps for a caret and the
        // 7 around the icon in its button.
        const SizedBox(width: 10),
        copy,
      ],
    );
  }
}

/// A home: its tile, its disk, and what it keeps, each under a rule in a
/// card.
class _HomeSetting extends StatefulWidget {
  const _HomeSetting({
    super.key,
    required this.home,
    required this.store,
    required this.erases,
    required this.reveal,
    required this.revealMemory,
  });

  final HomeView home;
  final ClientStore store;

  /// As [HomeMemory.erases].
  final bool erases;

  /// Whether Settings opened at it, or at its memory.
  final bool reveal;
  final bool revealMemory;

  @override
  State<_HomeSetting> createState() => _HomeSettingState();
}

class _HomeSettingState extends State<_HomeSetting> {
  /// Keep what the user typed as a card comes or goes around them.
  final GlobalKey connections = GlobalKey();
  final GlobalKey memory = GlobalKey();
  final GlobalKey secrets = GlobalKey();

  @override
  Widget build(BuildContext context) {
    final home = this.widget.home;
    final store = this.widget.store;
    final settings = store.settings.value;
    final inCard = InCard.of(context);
    final tile = HomeTile(
      home: home,
      credits: store.readCredit,
      note: homeNote(home),
      dispatch: store.dispatch,
      onPair: () => showPairDialog(context, store, home.id),
      onCredits: () => openCredits(context, store),
      onUpdate: () => restartToUpdate(context, store, home.id),
    );
    final parts = [
      if (home.disk case final disk?) DiskRow(disk: disk),
      if (showsConnections(home))
        HomeConnections(
          key: this.connections,
          home: home,
          settings: settings,
          store: store,
        ),
      if (!removing(home))
        HomeMemory(
          key: this.memory,
          home: home,
          on: settings?.memory ?? true,
          dispatch: store.dispatch,
          erases: this.widget.erases,
          reveal: this.widget.revealMemory,
        ),
      if (!removing(home))
        HomeSecrets(
          key: this.secrets,
          home: home,
          credits: store.readCredit,
          dispatch: store.dispatch,
        ),
    ];
    final remove = home.deletion == null || removing(home)
        ? null
        : TextButton(
            onPressed: () => showRemoveHomeDialog(context, store, home.id),
            style: TextButton.styleFrom(
              foregroundColor: LxPalette.of(context).error,
              visualDensity: VisualDensity.compact,
              // Its words on the card's margin.
              padding: inCard ? EdgeInsets.zero : null,
            ),
            child: const Text("Remove this home"),
          );

    if (inCard) {
      Widget band(Widget part, {double vertical = cardPadding}) => Container(
        alignment: Alignment.centerLeft,
        padding: EdgeInsets.symmetric(
          horizontal: cardPadding,
          vertical: vertical,
        ),
        decoration: BoxDecoration(
          border: Border(top: BorderSide(color: LxPalette.of(context).border)),
        ),
        child: part,
      );
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          CardTitle(child: tile),
          for (final part in parts) band(part),
          // The button is taller than a line of words by as much.
          if (remove != null) band(remove, vertical: cardPadding - 7),
        ],
      );
    }
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.s200),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _Place(reveal: this.widget.reveal, child: tile),
          ...parts,
          // Under the tile's title.
          if (remove != null)
            Padding(padding: const EdgeInsets.only(left: 36), child: remove),
        ],
      ),
    );
  }
}

/// Locks the app or signs out: rows, under a rule that sets them apart from
/// the device's own choices, with `sendFeedback`'s before them; or in a card,
/// buttons, each with what it does beside it.
class _Leave extends StatelessWidget {
  const _Leave({
    required this.sendFeedback,
    required this.onLock,
    required this.onSignOut,
  });

  final SendFeedback? sendFeedback;
  final VoidCallback onLock;
  final VoidCallback onSignOut;

  @override
  Widget build(BuildContext context) {
    const lock = Text("Lock");
    const lockLine = Description(
      "Keeps the account on this device, locked until you enter your "
      "password",
    );
    const signOutLine = Description("Removes the account from this device");
    if (InCard.of(context)) {
      TableRow row(IconData icon, Widget label, VoidCallback act, Widget line) {
        return TableRow(
          children: [
            Align(
              alignment: Alignment.centerLeft,
              heightFactor: 1,
              child: OutlinedButton.icon(
                onPressed: act,
                style: smallOutlined(),
                icon: Icon(icon, size: 16),
                label: label,
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: Space.s400,
                vertical: Space.s200,
              ),
              child: line,
            ),
          ],
        );
      }

      return Table(
        columnWidths: const {0: IntrinsicColumnWidth()},
        defaultVerticalAlignment: TableCellVerticalAlignment.middle,
        children: [
          row(LxIcons.lock, lock, this.onLock, lockLine),
          row(
            LxIcons.logout,
            const Text("Sign out"),
            this.onSignOut,
            signOutLine,
          ),
        ],
      );
    }

    final p = LxPalette.of(context);
    return Column(
      children: [
        const _Rule(),
        if (this.sendFeedback case final send?)
          ListTile(
            leading: const Icon(LxIcons.feedback),
            title: Text(feedback.action),
            onTap: () => shareFeedback(context, send),
          ),
        ListTile(
          leading: const Icon(LxIcons.lock),
          title: lock,
          subtitle: lockLine,
          onTap: this.onLock,
        ),
        ListTile(
          leading: Icon(LxIcons.logout, color: p.error),
          title: Text("Sign out", style: TextStyle(color: p.error)),
          subtitle: signOutLine,
          onTap: this.onSignOut,
        ),
      ],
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
    entry: (name: this.name, icon: this.icon),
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

/// Around a part's text and buttons, under its title, with room before what
/// follows, as a tile has of its own.
const EdgeInsets _partPadding = EdgeInsets.fromLTRB(
  Space.s400,
  Space.s100,
  Space.s400,
  Space.s300,
);

/// Where the page can go: to `child`, a section's heading or a home's tile.
class _Place extends StatefulWidget {
  const _Place({this.entry, this.reveal = false, required this.child});

  /// How the menu of sections lists it, if it does.
  final ({String name, IconData icon})? entry;

  /// Goes here once built, as Settings opened at it.
  final bool reveal;

  final Widget child;

  @override
  State<_Place> createState() => _PlaceState();
}

class _PlaceState extends State<_Place> {
  /// The menu's sections, this one among them while it is built, if the menu
  /// lists it.
  Set<_PlaceState>? sections;

  /// Out of Tab's order: Tab goes on from here once the page goes here.
  final FocusNode focus = FocusNode(skipTraversal: true);

  @override
  void initState() {
    super.initState();
    if (this.widget.entry != null) {
      final sections = _SettingsPageState.of(this.context).sections;
      sections.add(this);
      this.sections = sections;
    }
    if (!this.widget.reveal) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) unawaited(this.go());
    });
  }

  @override
  void dispose() {
    this.sections?.remove(this);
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

/// The app bar's menu of the page's sections, which goes to the one picked.
// TODO(ai): Remove once the app shows the Settings overview.
class _SectionsMenu extends StatelessWidget {
  const _SectionsMenu();

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return PopupMenuButton<_PlaceState>(
      tooltip: "Sections",
      icon: const Icon(LxIcons.menu),
      position: PopupMenuPosition.under,
      onSelected: (place) => unawaited(place.go()),
      itemBuilder: (context) => [
        for (final place in _SettingsPageState.of(context).inOrder)
          if (place.widget.entry case (:final name, :final icon))
            PopupMenuItem(
              value: place,
              child: Row(
                children: [
                  Icon(icon, size: 18, color: p.fgSecondary),
                  const SizedBox(width: Space.s300),
                  Flexible(child: Text(name)),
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
    return OptionList(
      options: [
        for (final mode in ThemeMode.values) (mode, _appearanceLabel(mode)),
      ],
      value: appearance.value,
      onPick: appearance.choose,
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
    };
    final refused = account.emailRefused
        ? Description(
            "Mail to this address isn't getting through. Change the "
            "address, or notices and a reset link won't reach you.",
            color: p.warning,
          )
        : null;
    final line = current != null && !this.editing
        ? const Description(
            "You sign in with this email. Each sign-in with the email "
            "takes a code from your inbox.",
          )
        : null;
    final address = Text(current ?? "None");

    // In a card, the buttons are at the right of the address.
    if (InCard.of(context)) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Space.s200,
        children: [
          Row(
            spacing: Space.s400,
            children: [
              Expanded(
                child: DefaultTextStyle.merge(
                  style: Fonts.fontUI.copyWith(fontSize: Fonts.size200),
                  child: address,
                ),
              ),
              if (!this.editing) actions,
            ],
          ),
          ?refused,
          ?line,
          // The form, apart from the address it changes.
          if (this.editing)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: actions,
            ),
        ],
      );
    }

    // The tile's own padding, for what is under it.
    const inset = EdgeInsets.symmetric(horizontal: Space.s400);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ListTile(title: address),
        if (refused != null)
          Padding(
            padding: inset.copyWith(bottom: Space.s200),
            child: refused,
          ),
        if (line != null) Padding(padding: inset, child: line),
        Padding(
          padding: inset.copyWith(top: Space.s300, bottom: Space.s300),
          child: actions,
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
            fontSize: InCard.of(this.context) ? Fonts.size200 : null,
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

const String _modelTitle = "Model for new chats";

const String _privacyId = "privacy";
const String _emailId = "email";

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
        if (titleOverride == null) PartHeading(title, first: true),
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
                      ModelChoice(:final model) => Text(
                        model.name,
                        overflow: TextOverflow.ellipsis,
                      ),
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
    final inCard = InCard.of(context);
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
          // Not bolder than the other settings' values.
          style: inCard
              ? Fonts.fontUI.copyWith(color: LxPalette.of(context).foreground)
              : null,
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

/// A setting's menu in its place: in a card, a field of its own.
class _MenuField extends StatelessWidget {
  const _MenuField({required this.menu});

  final Widget menu;

  @override
  Widget build(BuildContext context) {
    if (!InCard.of(context)) {
      // Open at its first choice, the menu starts above the tile, where the
      // title over it ends: with this room, it leaves the title's letters
      // whole.
      return Padding(
        padding: const EdgeInsets.only(top: Space.s200),
        child: ListTile(title: this.menu),
      );
    }
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: Space.s300, vertical: 9),
      decoration: BoxDecoration(
        border: Border.all(color: LxPalette.of(context).border),
        borderRadius: BorderRadius.circular(LxRadius.r300),
      ),
      child: this.menu,
    );
  }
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
class _EffortSetting extends StatelessWidget {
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

  static const _EffortChoice _lastUsed = (lastUsed: true, level: null);

  @override
  Widget build(BuildContext context) {
    final settings = this.settings;
    final waits = this.waits;
    final level = this.efforts.contains(settings.effort)
        ? settings.effort
        : null;
    final names = <(_EffortChoice, String)>[
      (_lastUsed, "Last used"),
      for (final level in [null, ...this.efforts])
        ((lastUsed: false, level: level), EffortPicker.nameOf(level)),
    ];
    // One node, which a screen reader calls by the title.
    final menu = MergeSemantics(
      child: Semantics(
        label: _effortTitle,
        child: _Unpressable(
          unpressable: waits != null,
          child: DropdownButton<_EffortChoice>(
            value: settings.effortFixed
                ? (lastUsed: false, level: level)
                : _lastUsed,
            isExpanded: true,
            // As tall as the model's.
            itemHeight: null,
            underline: const SizedBox.shrink(),
            // Not bolder than the other settings' values.
            style: InCard.of(context)
                ? Fonts.fontUI.copyWith(color: LxPalette.of(context).foreground)
                : null,
            // In the arrow's box. A screen reader hears that it waits.
            icon: waits == null
                ? null
                : const SizedBox.square(
                    dimension: 24,
                    child: Center(child: Spinner(label: "Loading")),
                  ),
            onChanged: (choice) {
              if (choice == null || waits != null) return;
              this.dispatch(
                choice.lastUsed
                    ? const rs.UnfixNewChatEffortIntent()
                    : rs.FixNewChatEffortIntent(effort: choice.level),
              );
            },
            // Unnamed, the name keeps its room.
            selectedItemBuilder: (context) => [
              for (final (_, name) in names)
                Opacity(
                  opacity: waits == PickWaits.unnamed ? 0 : 1,
                  child: Text(name),
                ),
            ],
            items: [
              for (final (choice, name) in names)
                DropdownMenuItem(value: choice, child: Text(name)),
            ],
          ),
        ),
      ),
    );
    return _MenuField(menu: menu);
  }
}

/// Keeps `child` from a press while `unpressable`, by a pointer and by the
/// keys that press what has the focus. The child keeps its look, and the
/// focus, which disabling it would take.
class _Unpressable extends StatelessWidget {
  const _Unpressable({required this.unpressable, required this.child});

  final bool unpressable;
  final Widget child;

  /// Whether `event` presses what has the focus.
  static bool _presses(KeyEvent event) =>
      WidgetsApp.defaultShortcuts.entries.any(
        (shortcut) =>
            (shortcut.value is ActivateIntent ||
                shortcut.value is ButtonActivateIntent) &&
            shortcut.key.accepts(event, HardwareKeyboard.instance),
      );

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: (_, event) => this.unpressable && _presses(event)
        ? KeyEventResult.handled
        : KeyEventResult.ignored,
    child: IgnorePointer(ignoring: this.unpressable, child: this.child),
  );
}

/// Which calls wait for approval, and whether mail and invites do.
class _ApprovalSettings extends StatelessWidget {
  const _ApprovalSettings({
    required this.store,
    required this.settings,
    required this.asking,
    this.item,
  });

  final ClientStore store;
  final SettingsView settings;

  /// The option group to show when opened by a specific Settings row.
  final rs.SettingsItem? item;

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
        if (this.item == null || this.item is rs.ApprovalSettingsItem) ...[
          if (this.item == null)
            const PartHeading("Before the agent changes things"),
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
        if (this.item == null && InCard.of(context))
          const SizedBox(height: Space.s500),
        if (this.item == null || this.item is rs.SendingSettingsItem) ...[
          // A mail sent can't be taken back, so going ahead asks first.
          if (this.item == null) PartHeading(send.label),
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
  Widget build(BuildContext context) => SwitchListTile.adaptive(
    title: const Text("Remember across chats"),
    subtitle: const Description(
      "When this setting is off, new chats start without the "
      "memory, and your agent adds nothing to the memory. The "
      "memory stays until you clear it.",
    ),
    value: this.settings.memory,
    onChanged: (memory) => this.store.setSettings(memory: memory),
  );
}

/// "While you're away": its `lines`, and the `wake` they offer, if one.
class _Away extends StatelessWidget {
  const _Away({required this.lines, required this.wake, required this.onWake});

  final List<String> lines;
  final String? wake;
  final VoidCallback onWake;

  @override
  Widget build(BuildContext context) => Padding(
    padding: InCard.margin(context, _partPadding),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s200,
          children: [for (final line in this.lines) Description(line)],
        ),
        if (this.wake case final wake?) ...[
          const SizedBox(height: Space.s300),
          OutlinedButton(
            onPressed: this.onWake,
            style: smallOutlined(),
            child: Text(wake),
          ),
        ],
      ],
    ),
  );
}

/// The way to the routines, a page of their own. On a page, it is as far
/// from the memory's setting, which it is no part of, as a title would be.
class _RoutinesTile extends StatelessWidget {
  const _RoutinesTile({required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final inCard = InCard.of(context);
    return Padding(
      padding: EdgeInsets.only(top: inCard ? 0 : Space.s300),
      child: ListTile(
        contentPadding: inCard
            ? const EdgeInsets.symmetric(horizontal: cardPadding)
            : null,
        minVerticalPadding: inCard ? cardPadding : null,
        title: const Text("Your routines"),
        subtitle: const Description("Prompts your homes run on a schedule"),
        trailing: const Icon(LxIcons.chevronRight),
        onTap: this.onTap,
      ),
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
