part of 'settings.dart';

/// Opens the overview and its row and attention destinations.
class _SettingsRoutes {
  _SettingsRoutes(this.store, this.onChat);

  final ClientStore store;
  final ValueChanged<String?> onChat;

  /// The overview to focus after a home is removed.
  final overviewPage = GlobalKey<_SettingsOverviewPageState>();

  /// Opens Settings with the You card or a detail already selected.
  Future<void> overview(
    BuildContext context, {
    String? homeOf,
    String? memoryOf,
    required bool sharedLinks,
    required bool about,
    required bool verification,
    required bool privacy,
    required bool email,
  }) {
    final closed = this.push(
      context,
      (_) => _SettingsOverviewPage(
        key: this.overviewPage,
        routes: this,
        about: about,
      ),
    );
    final (label, item) = switch ((homeOf, memoryOf)) {
      (_, _?) => ("Memory", const rs.MemorySettingsItem()),
      (final home?, _) => (
        this.store.home(home)?.name ?? "Home",
        rs.HomeSettingsItem(home: home),
      ),
      _ when sharedLinks => (
        "Shared links",
        const rs.SharedLinksSettingsItem(count: 0),
      ),
      _ when verification => (
        "Verification",
        const rs.VerificationSettingsItem(),
      ),
      _ when privacy => ("Privacy", const rs.PrivacySettingsItem()),
      _ when email => ("Email", const rs.EmailSettingsItem()),
      _ => ("", null),
    };
    if (item != null) {
      unawaited(this.openDetail(context, label, item, memoryOf: memoryOf));
    }
    return closed;
  }

  /// Pushes a Settings page on the caller's navigator.
  Future<void> push(BuildContext context, WidgetBuilder build) =>
      Navigator.of(context).push(MaterialPageRoute<void>(builder: build));

  /// Closes the home detail after its removal succeeds.
  Future<void> removeHome(BuildContext context, String home) async {
    final route = ModalRoute.of(context);
    final removed = await showRemoveHomeDialog(context, this.store, home);
    if (removed == null ||
        !context.mounted ||
        route == null ||
        !route.isCurrent) {
      return;
    }

    Navigator.of(context).pop();
    await route.completed;
    await this.overviewPage.currentState?.homeRemoved(removed);
  }

  /// Rebuilds the detail from live account, home and settings data.
  Future<void> detail(
    BuildContext context,
    String title,
    List<Widget> Function(BuildContext, AccountView, SettingsView) body, {
    bool card = false,
  }) => this.push(
    context,
    (_) => ListenableBuilder(
      listenable: Listenable.merge([
        this.store.session,
        this.store.settings,
        this.store.homes,
        this.store.models,
        this.store.credits,
      ]),
      builder: (context, _) {
        final session = this.store.session.value;
        final settings = this.store.settings.value;
        final content = switch ((session, settings)) {
          (ReadySessionView(:final account), final settings?) => [
            if (card)
              _SettingsDetailCard(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: Space.s300,
                  children: body(context, account, settings),
                ),
              )
            else
              ...body(context, account, settings),
          ],
          (ReadySessionView(), null) => const [
            Spinner(label: _loadingSettings),
          ],
          _ => const <Widget>[],
        };
        return _SettingsFrame(back: "Settings", title: title, body: content);
      },
    ),
  );

  /// Opens a projected row or performs its immediate action.
  Future<void> openRow(BuildContext context, rs.SettingsRow row) async {
    switch (row.item) {
      case rs.AccountNumberSettingsItem():
        if (this.store.session.value case ReadySessionView(:final account)) {
          await copyText(
            context,
            bareAccountNumber(account.number),
            what: "Account number",
          );
        }
      case rs.LockSettingsItem():
        Navigator.of(context).pop();
        this.store.dispatch(const rs.LockIntent());
      case rs.SignOutSettingsItem():
        await confirmSignOut(context, this.store);
      case rs.DeleteAccountSettingsItem():
        await confirmDeleteAccount(context, this.store);
      case rs.ShareFeedbackSettingsItem():
        if (this.store.sendFeedback case final send?) {
          await shareFeedback(context, send);
        }
      case rs.AddComputerSettingsItem():
        await this.push(
          context,
          (_) => AddComputerPage(
            store: this.store,
            layout: (_, body) =>
                _SettingsFrame(back: "Settings", title: row.label, body: body),
          ),
        );
      case rs.CreditsSettingsItem():
        await this.push(context, this.creditsPage);
      case rs.KeepBrowserUnlockedSettingsItem() ||
          rs.MacDownloadSettingsItem() ||
          rs.NotificationsSettingsItem():
        break;
      case rs.ApprovalSettingsItem() ||
          rs.AppearanceSettingsItem() ||
          rs.BotsAndRoutinesSettingsItem() ||
          rs.ConnectionSettingsItem() ||
          rs.ConnectorSettingsItem() ||
          rs.ConnectServiceSettingsItem() ||
          rs.CopiesOfFilesSettingsItem() ||
          rs.EffortSettingsItem() ||
          rs.EmailSettingsItem() ||
          rs.HomeSettingsItem() ||
          rs.MemorySettingsItem() ||
          rs.ModelSettingsItem() ||
          rs.NameSettingsItem() ||
          rs.PasswordSettingsItem() ||
          rs.PrivacySettingsItem() ||
          rs.RecoveryCodeSettingsItem() ||
          rs.SendingSettingsItem() ||
          rs.SendWithSettingsItem() ||
          rs.SharedLinksSettingsItem() ||
          rs.TimeZoneSettingsItem() ||
          rs.VerificationSettingsItem():
        await this.openDetail(context, row.label, row.item);
    }
  }

  /// Adds Escape to the standalone Credits page when opened from Settings.
  Widget creditsPage(BuildContext context) {
    final page = CreditsPage(store: this.store);
    if (!isDesktop) return page;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            Navigator.maybePop(context),
      },
      child: Focus(autofocus: true, skipTraversal: true, child: page),
    );
  }

  /// Opens the control or home named by the warning's target.
  Future<void> openAttention(
    BuildContext context,
    rs.SettingsAttention warning,
  ) => switch (warning.target) {
    rs.RecoveryCodeSettingsAttentionTarget() => this.openDetail(
      context,
      "Recovery code",
      const rs.RecoveryCodeSettingsItem(),
    ),
    rs.EmailSettingsAttentionTarget() => this.openDetail(
      context,
      "Email",
      const rs.EmailSettingsItem(),
    ),
    rs.ConnectionSettingsAttentionTarget(:final home, :final connection) =>
      this.openDetail(
        context,
        this.store
                .home(home)
                ?.connections
                .where((entry) => entry.id == connection)
                .firstOrNull
                ?.address ??
            "Connection",
        rs.ConnectionSettingsItem(home: home, connection: connection),
      ),
    rs.ConnectorSettingsAttentionTarget(:final home, :final connector) =>
      this.openDetail(
        context,
        this.store
                .home(home)
                ?.connectors
                .where((entry) => entry.id == connector)
                .firstOrNull
                ?.name ??
            "Service",
        rs.ConnectorSettingsItem(home: home, connector: connector),
      ),
    rs.RoutineKeySettingsAttentionTarget(:final routine) => this.detail(
      context,
      "Cloud's key",
      (_, _, settings) => [
        ...this.away(settings),
        RoutinesContent(
          store: this.store,
          onChat: this.onChat,
          routine: routine,
        ),
      ],
    ),
    rs.HomeSandboxSettingsAttentionTarget(:final home) => this.openDetail(
      context,
      this.store.home(home)?.name ?? "Home",
      rs.HomeSettingsItem(home: home),
      homeFocus: _HomeDetailFocus.sandbox,
    ),
    rs.HomeUpdateSettingsAttentionTarget(:final home) => this.openDetail(
      context,
      this.store.home(home)?.name ?? "Home",
      rs.HomeSettingsItem(home: home),
      homeFocus: _HomeDetailFocus.update,
    ),
    rs.NotificationsSettingsAttentionTarget() => Future.value(),
  };

  /// Builds the detail for a row's typed item.
  Future<void> openDetail(
    BuildContext context,
    String title,
    rs.SettingsItem item, {
    String? memoryOf,
    _HomeDetailFocus? homeFocus,
  }) => this.detail(
    context,
    title,
    (context, account, settings) {
      final store = this.store;
      return switch (item) {
        rs.ModelSettingsItem(:final model) => this.model(
          context,
          title,
          settings,
          model,
        ),
        rs.EffortSettingsItem(:final levels) => [
          _EffortSetting(
            settings: settings,
            efforts: this.currentEfforts(settings, levels),
            waits: store.effortWaits(null),
            dispatch: store.dispatch,
          ),
        ],
        rs.ApprovalSettingsItem() || rs.SendingSettingsItem() => [
          _ApprovalSettings(
            store: store,
            settings: settings,
            asking: stillAsking(store.homes.value),
            item: item,
          ),
        ],
        rs.MemorySettingsItem() => this.memory(settings, memoryOf),
        rs.PrivacySettingsItem() => [
          if (store.privacyControls case final prefs?)
            _PrivacySettings(
              store: store,
              prefs: prefs,
              memory: settings.memory,
            )
          else
            const Description("Privacy settings are unavailable."),
        ],
        rs.BotsAndRoutinesSettingsItem() => [
          ...this.away(settings),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: OutlinedButton.icon(
              onPressed: () => editRoutine(context, store, null),
              icon: const Icon(LxIcons.add),
              label: const Text("New routine"),
            ),
          ),
          RoutinesContent(store: store, onChat: this.onChat),
        ],
        rs.NameSettingsItem() || rs.TimeZoneSettingsItem() => [
          AboutYou(
            about: settings.about,
            dispatch: store.dispatch,
            deviceZone: app_rs.localTimeZone(),
            fields: item is rs.NameSettingsItem
                ? AboutFields.name
                : AboutFields.timeZone,
          ),
        ],
        rs.ConnectionSettingsItem(:final home) ||
        rs.ConnectorSettingsItem(:final home) => [
          if (store.home(home) case final view?) ...[
            Description("On ${view.name}"),
            _SettingsDetailCard(
              child: HomeConnections(
                home: view,
                settings: settings,
                store: store,
                selection: item,
              ),
            ),
          ] else
            const Description(_homeUnavailable),
        ],
        rs.ConnectServiceSettingsItem() => [
          _ConnectService(routes: this, item: item),
        ],
        rs.HomeSettingsItem(:final home) => [
          if (store.home(home) case final view?)
            _SettingsHomeDetail(
              routes: this,
              home: view,
              focus: homeFocus,
              onRemove: () => this.removeHome(context, home),
            )
          else
            const Description(_homeUnavailable),
        ],
        rs.RecoveryCodeSettingsItem() => [
          RecoveryCodeSetting(store: store, account: account),
        ],
        rs.EmailSettingsItem() => [
          EmailSetting(store: store, account: account),
        ],
        rs.PasswordSettingsItem() => [
          ChangePasswordForm(store: store, changing: account.changingPassword),
        ],
        rs.SharedLinksSettingsItem() => [
          if (settings.overview?.cards.any(
                (card) => card.rows.any(
                  (row) => row.item is rs.SharedLinksSettingsItem,
                ),
              ) ??
              false)
            _SettingsDetailCard(
              child: SharedLinksList(store: store, shares: account.shares),
            )
          else
            const Description("Shared links are unavailable."),
        ],
        rs.AppearanceSettingsItem() => [const _AppearanceSetting()],
        rs.SendWithSettingsItem() => [const _SendKeySetting()],
        rs.CopiesOfFilesSettingsItem() => [
          _FileCacheSetting(cache: account.fileCache, dispatch: store.dispatch),
        ],
        rs.VerificationSettingsItem() => [
          const Description(verificationIntro),
          if (store.privacyControls?.inForce.teeOnly == false)
            const Description(
              "These model checks apply to TEE models. $_outsideTeeReaders",
            ),
          ...this.away(settings),
          for (final part in verificationParts(settings.verification))
            _SettingsDetailCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: Space.s200,
                children: [PartHeading(part.title), ...part.lines],
              ),
            ),
        ],
        rs.AccountNumberSettingsItem() ||
        rs.AddComputerSettingsItem() ||
        rs.CreditsSettingsItem() ||
        rs.DeleteAccountSettingsItem() ||
        rs.KeepBrowserUnlockedSettingsItem() ||
        rs.LockSettingsItem() ||
        rs.MacDownloadSettingsItem() ||
        rs.NotificationsSettingsItem() ||
        rs.ShareFeedbackSettingsItem() ||
        rs.SignOutSettingsItem() => const [],
      };
    },
    card: switch (item) {
      rs.ApprovalSettingsItem() ||
      rs.AppearanceSettingsItem() ||
      rs.CopiesOfFilesSettingsItem() ||
      rs.EffortSettingsItem() ||
      rs.EmailSettingsItem() ||
      rs.ModelSettingsItem() ||
      rs.NameSettingsItem() ||
      rs.PasswordSettingsItem() ||
      rs.PrivacySettingsItem() ||
      rs.RecoveryCodeSettingsItem() ||
      rs.SendingSettingsItem() ||
      rs.SendWithSettingsItem() ||
      rs.TimeZoneSettingsItem() => true,
      _ => false,
    },
  );

  /// Reads the latest projected effort choices while the detail stays open.
  List<String> currentEfforts(SettingsView settings, List<String> initial) =>
      settings.overview?.cards
          .expand((card) => card.rows)
          .map((row) => row.item)
          .whereType<rs.EffortSettingsItem>()
          .firstOrNull
          ?.levels ??
      initial;

  /// Shows the default model picker for the active privacy mode and prices.
  List<Widget> model(
    BuildContext context,
    String title,
    SettingsView settings,
    String? initial,
  ) {
    final store = this.store;
    final id = store.unlockedDefault ?? store.defaultModel ?? initial;
    final catalog = store.models.value;
    final name = catalog.where((model) => model.id == id).firstOrNull?.name;
    final prefs = store.privacyControls;
    if (prefs == null) {
      return [_ModelSetting(store: store, settings: settings, lastModel: name)];
    }

    final locked = prefs.inForce.teeOnly;
    final fixed = switch ((locked, prefs.asked.unlockedModel)) {
      (true, _) => prefs.lockedModelFixed ? prefs.lockedModel : null,
      (false, rs.FixedModelChoiceView(:final model)) => model,
      _ => null,
    };
    return [
      _PrivacySettings(
        store: store,
        prefs: prefs,
        memory: settings.memory,
      ).defaultMenu(
        locked: locked,
        model: fixed,
        titleOverride: title,
        lastModel: name,
      ),
      if (hasPrices(catalog))
        Align(
          alignment: AlignmentDirectional.centerStart,
          child: OutlinedButton(
            onPressed: () => openModelPrices(context, catalog),
            child: const Text(pricesItem),
          ),
        ),
    ];
  }

  /// Shows what can finish while the device is away and how to wake its home.
  List<Widget> away(SettingsView settings) {
    final wake = _depositWake(
      settings,
      this.store.homes.value,
      this.store.readCredit,
    );
    final lines = depositLines(settings, wake: wake?.label);
    if (lines.isEmpty) return const [];
    return [
      _SettingsDetailCard(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Space.s200,
          children: [
            const PartHeading("While you're away"),
            _Away(
              lines: lines,
              wake: wake?.label,
              onWake: () {
                if (wake != null) {
                  this.store.dispatch(rs.WakeIntent(home: wake.home.id));
                }
              },
            ),
          ],
        ),
      ),
    ];
  }

  /// Shows the memory switch and each home's notes or editor.
  List<Widget> memory(SettingsView settings, String? memoryOf) => [
    _SettingsDetailCard(
      child: _MemorySwitch(store: this.store, settings: settings),
    ),
    for (final home in this.store.homes.value)
      if (!removing(home))
        _SettingsDetailCard(
          key: ValueKey(home.id),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              PartHeading(home.name),
              Builder(
                builder: (context) => HomeMemory(
                  home: home,
                  on: settings.memory,
                  dispatch: this.store.dispatch,
                  erases: erasesEntries(this.store.session.value),
                  reveal: memoryOf == home.id,
                  readOnly: !home.memory.canEdit,
                  onPair: !home.memory.canEdit && _needsPairing(home)
                      ? () => showPairDialog(context, this.store, home.id)
                      : null,
                ),
              ),
              _SettingsLine(
                label: "About ${home.name}",
                inset: 0,
                onTap: (context) => this.openDetail(
                  context,
                  home.name,
                  rs.HomeSettingsItem(home: home.id),
                ),
              ),
            ],
          ),
        ),
  ];
}

class _Away extends StatelessWidget {
  const _Away({required this.lines, required this.wake, required this.onWake});

  final List<String> lines;
  final String? wake;
  final VoidCallback onWake;

  @override
  Widget build(BuildContext context) => Column(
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
          style: smallOutlined(context, touchTarget: true),
          child: Text(wake),
        ),
      ],
    ],
  );
}

/// Whether this device still needs the home computer's pairing code.
bool _needsPairing(HomeView home) => switch (home.state) {
  rs.UnpairedHomeState(pairing: rs.NeedsCodePairingState()) => true,
  _ => false,
};

/// Frames an existing settings control in a detail card.
class _SettingsDetailCard extends StatelessWidget {
  const _SettingsDetailCard({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      border: Border.all(color: LxPalette.of(context).border),
      borderRadius: BorderRadius.circular(LxRadius.r400),
    ),
    child: Padding(
      padding: const EdgeInsets.all(Space.s400),
      child: InCard(child: this.child),
    ),
  );
}

/// Which remedy a warning opens on the home's detail page.
enum _HomeDetailFocus { sandbox, update }

/// One home's status, default, secrets and available actions.
class _SettingsHomeDetail extends StatelessWidget {
  const _SettingsHomeDetail({
    required this.routes,
    required this.home,
    required this.onRemove,
    this.focus,
  });

  final _SettingsRoutes routes;
  final HomeView home;
  final VoidCallback onRemove;
  final _HomeDetailFocus? focus;

  @override
  Widget build(BuildContext context) {
    final store = this.routes.store;
    final home = this.home;
    return _SettingsDetailCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Space.s300,
        children: [
          if (this.focus == _HomeDetailFocus.update && home.update == null)
            Description(
              updateLine(home) ??
                  "Update lexebot on ${home.name}, then try connecting again.",
            ),
          HomeTile(
            home: home,
            credits: store.readCredit,
            note: computerDeleted(home) ?? newComputer(home),
            dispatch: store.dispatch,
            onPair: () => showPairDialog(context, store, home.id),
            onCredits: () => openCredits(context, store),
            onUpdate: () => restartToUpdate(context, store, home.id),
          ),
          if (sandboxLine(home) case final sandbox?)
            _Place(
              reveal: this.focus == _HomeDetailFocus.sandbox,
              child: Description(sandbox),
            ),
          if (home.disk case final disk?) DiskRow(disk: disk),
          if (!removing(home)) ...[
            _SettingsLine(
              label: "New chats go here",
              value: home.selected ? "On" : "Off",
              trailing: home.selected ? LxIcons.check : null,
              inset: 0,
              onTap: (_) async {
                if (!home.selected) {
                  store.dispatch(rs.SelectHomeIntent(home: home.id));
                }
              },
            ),
            HomeSecrets(
              home: home,
              credits: store.readCredit,
              dispatch: store.dispatch,
            ),
            if (showsConnections(home))
              _SettingsLine(
                label: "Connections",
                inset: 0,
                onTap: (context) => this.routes.detail(
                  context,
                  "Connections on ${home.name}",
                  (_, _, settings) => [
                    if (store.home(home.id) case final view?)
                      _SettingsDetailCard(
                        child: HomeConnections(
                          home: view,
                          settings: settings,
                          store: store,
                        ),
                      ),
                  ],
                ),
              ),
            if (home.deletion != null)
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: TextButton(
                  onPressed: this.onRemove,
                  style: TextButton.styleFrom(
                    foregroundColor: LxPalette.of(context).error,
                    padding: EdgeInsets.zero,
                  ),
                  child: const Text("Remove this home"),
                ),
              ),
          ],
        ],
      ),
    );
  }
}

/// Chooses an eligible home before showing its offered services.
class _ConnectService extends StatelessWidget {
  const _ConnectService({required this.routes, required this.item});

  final _SettingsRoutes routes;
  final rs.ConnectServiceSettingsItem item;

  @override
  Widget build(BuildContext context) {
    final store = this.routes.store;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s300,
      children: [
        for (final id in this.item.homes)
          if (store.home(id) case final home?)
            _SettingsLine(
              key: ValueKey(id),
              label: home.name,
              leading: homeIcon(home),
              onTap: (context) => this.routes.detail(
                context,
                "Connect a service",
                (_, _, settings) => [
                  if (store.home(id) case final home?) ...[
                    Description("On ${home.name}"),
                    if (offeredWake(home, store.readCredit) case final wake?
                        when home.connect.can == null)
                      Align(
                        alignment: AlignmentDirectional.centerStart,
                        child: OutlinedButton(
                          onPressed: () =>
                              store.dispatch(rs.WakeIntent(home: id)),
                          child: Text(wake),
                        ),
                      ),
                    _SettingsDetailCard(
                      child: HomeConnections(
                        home: home,
                        settings: settings,
                        store: store,
                        selection: this.item,
                      ),
                    ),
                  ] else
                    const Description(_homeUnavailable),
                ],
              ),
            ),
      ],
    );
  }
}
