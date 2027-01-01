part of 'settings.dart';

/// The narrowest window that fits the two Settings columns.
const _settingsWide = 1040.0;

/// The Settings warnings shown on this device. Native builds have no
/// notification preference or permission flow.
List<rs.SettingsAttention> _settingsAttention(SettingsView? settings) =>
    settings?.overview?.attention ?? const [];

/// Opens Settings from Chats and marks it when a setting needs attention.
class SettingsButton extends StatelessWidget {
  /// Builds the Chats entry point with its platform-specific tooltip.
  const SettingsButton({
    super.key,
    required this.store,
    required this.onPressed,
    this.iconSize,
    this.tooltip = "Settings",
  });

  /// Supplies the same settings snapshot as the overview.
  final ClientStore store;

  /// Opens the Settings route.
  final VoidCallback onPressed;

  /// The sidebar glyph size, or the surrounding toolbar's default.
  final double? iconSize;

  /// The visible tooltip, including the shortcut where offered.
  final String tooltip;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: this.store.settings,
    builder: (context, settings, _) {
      final needsAttention = _settingsAttention(settings).isNotEmpty;
      return IconButton(
        tooltip: this.tooltip,
        onPressed: this.onPressed,
        icon: Badge(
          isLabelVisible: needsAttention,
          backgroundColor: LxPalette.of(context).warning,
          child: Icon(
            LxIcons.settings,
            size: this.iconSize,
            semanticLabel: needsAttention ? "Needs your attention" : null,
          ),
        ),
      );
    },
  );
}

/// The projected cards, attention rows and version at the foot.
class _SettingsOverviewPage extends StatefulWidget {
  const _SettingsOverviewPage({
    super.key,
    required this.routes,
    required this.about,
  });

  final _SettingsRoutes routes;
  final bool about;

  @override
  State<_SettingsOverviewPage> createState() => _SettingsOverviewPageState();
}

class _SettingsOverviewPageState extends State<_SettingsOverviewPage> {
  final titlePlace = GlobalKey<_PlaceState>();
  final GlobalKey you = GlobalKey();
  bool revealed = false;
  String? removalNote;

  ClientStore get store => this.widget.routes.store;

  /// Focuses the heading and announces the removed home.
  Future<void> homeRemoved(String name) async {
    if (ModalRoute.isCurrentOf(this.context) != true) return;
    await this.titlePlace.currentState?.go(animate: false);
    if (!this.mounted || ModalRoute.isCurrentOf(this.context) != true) return;
    final note = "$name removed.";
    this.setState(() => this.removalNote = note);
    announce(this.context, note);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([this.store.session, this.store.settings]),
    builder: (context, _) {
      final settings = this.store.settings.value;
      final overview = settings?.overview;
      final ready = this.store.session.value is ReadySessionView;
      return _SettingsFrame(
        back: "Back to chats",
        title: "Settings",
        titlePlace: this.titlePlace,
        maxWidth: 1400,
        body: !ready
            ? const []
            : overview == null
            ? const [Spinner(label: _loadingSettings)]
            : this.content(context, settings!, overview),
      );
    },
  );

  List<Widget> content(
    BuildContext context,
    SettingsView settings,
    rs.SettingsOverview overview,
  ) {
    final wide = MediaQuery.sizeOf(context).width >= _settingsWide;
    final cards = [
      for (final card in overview.cards)
        _OverviewCard(
          key: card.kind == rs.SettingsCardKind.you
              ? this.you
              : ValueKey(card.kind),
          card: card,
          routes: this.widget.routes,
        ),
    ];
    // Both layouts follow the client order. Account starts the right column.
    final split = overview.cards.indexWhere(
      (card) => card.kind == rs.SettingsCardKind.account,
    );
    Widget column(Iterable<Widget> cards) => Column(
      spacing: Space.s300,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: cards.toList(),
    );
    if (this.widget.about && !this.revealed) {
      this.revealed = true;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (this.you.currentContext case final target?) {
          Scrollable.ensureVisible(target);
        }
      });
    }
    return [
      if (this.removalNote case final note?) DoneNote(note),
      for (final warning in _settingsAttention(settings))
        _SettingsLine(
          key: ValueKey(warning.target),
          label: warning.label,
          leading: LxIcons.warning,
          warning: true,
          onTap: (context) =>
              this.widget.routes.openAttention(context, warning),
        ),
      if (wide && split > 0)
        Row(
          spacing: Space.s600,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(child: column(cards.take(split))),
            Expanded(child: column(cards.skip(split))),
          ],
        )
      else
        column(cards),
      Align(
        alignment: AlignmentDirectional.centerStart,
        child: _Version(
          store: this.store,
          onFive: () => openDebug(
            context,
            this.store,
            onNewChat: () {
              if (!context.mounted) return;
              Navigator.of(context).pop();
              this.widget.routes.onChat(null);
            },
          ),
        ),
      ),
    ];
  }
}

/// A projected card with rows available on this device.
class _OverviewCard extends StatelessWidget {
  const _OverviewCard({super.key, required this.card, required this.routes});

  final rs.SettingsCard card;
  final _SettingsRoutes routes;

  /// The home for grouping saved connections and services.
  static String? connectionHome(rs.SettingsItem item) => switch (item) {
    rs.ConnectionSettingsItem(:final home) => home,
    rs.ConnectorSettingsItem(:final home) => home,
    _ => null,
  };

  /// Whether this device can offer the projected row.
  bool shows(BuildContext context, rs.SettingsItem item) => switch (item) {
    rs.KeepBrowserUnlockedSettingsItem() ||
    rs.MacDownloadSettingsItem() ||
    rs.NotificationsSettingsItem() => false,
    // A phone's Enter always breaks the line.
    rs.SendWithSettingsItem() => isDesktop,
    rs.ShareFeedbackSettingsItem() =>
      this.routes.store.sendFeedback != null &&
          !isDesktop &&
          MediaQuery.sizeOf(context).width < LxBreakpoints.wide,
    _ => true,
  };

  /// The displayed value, formatted here for this device where needed.
  String? value(BuildContext context, rs.SettingsRow row) => switch (row.item) {
    rs.AppearanceSettingsItem() => _appearanceLabel(
      Appearance.of(context).value,
    ),
    rs.SendWithSettingsItem() => SendKey.at(context).label(),
    rs.TimeZoneSettingsItem(:final zone?) => zoneName(zone),
    rs.TimeZoneSettingsItem() => switch (app_rs.localTimeZone()) {
      final zone? => "${zoneName(zone)} · This device",
      null => row.value,
    },
    rs.CreditsSettingsItem(:final balance?) => [
      ?balance.tier,
      "${creditNumber(balance.left, locale: Localizations.localeOf(context).toString())} left",
    ].join(" · "),
    rs.ConnectorSettingsItem(:final tools?) => toolCount(tools),
    rs.SharedLinksSettingsItem(:final count) =>
      count == 1 ? "1 link" : "$count links",
    _ => row.value,
  };

  /// The icon shown before the row label, if any.
  IconData? icon(rs.SettingsItem item) => switch (item) {
    rs.HomeSettingsItem(:final home) => switch (this.routes.store.home(home)) {
      final view? => homeIcon(view),
      null => null,
    },
    rs.ConnectorSettingsItem() => LxIcons.plug,
    rs.ConnectServiceSettingsItem() ||
    rs.AddComputerSettingsItem() => LxIcons.add,
    _ => null,
  };

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final rows = this.card.rows
        .where((row) => this.shows(context, row.item))
        .toList();
    final grouped =
        rows.map((row) => connectionHome(row.item)).nonNulls.toSet().length > 1;
    return Material(
      color: p.background,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(LxRadius.r400),
        side: BorderSide(color: p.border),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _SettingsHeading(this.card.title),
          for (final (index, row) in rows.indexed) ...[
            if (index > 0) Divider(color: p.border, height: 1),
            if (connectionHome(row.item) case final id?
                when grouped &&
                    (index == 0 || connectionHome(rows[index - 1].item) != id))
              _SettingsHeading(
                this.routes.store.home(id)?.name ?? _homeUnavailable,
                subdued: true,
              ),
            _SettingsLine(
              key: ValueKey(switch (row.item) {
                rs.HomeSettingsItem(:final home) => (
                  row.item.runtimeType,
                  home,
                ),
                rs.ConnectionSettingsItem(:final home, :final connection) => (
                  row.item.runtimeType,
                  home,
                  connection,
                ),
                rs.ConnectorSettingsItem(:final home, :final connector) => (
                  row.item.runtimeType,
                  home,
                  connector,
                ),
                _ => row.item.runtimeType,
              }),
              label: row.label,
              value: this.value(context, row),
              leading: this.icon(row.item),
              leadingSpace: this.card.kind == rs.SettingsCardKind.connections,
              trailing: switch (row.item) {
                rs.LockSettingsItem() ||
                rs.SignOutSettingsItem() ||
                rs.DeleteAccountSettingsItem() => null,
                rs.AccountNumberSettingsItem() => LxIcons.copy,
                _ => LxIcons.chevronRight,
              },
              copy: row.item is rs.AccountNumberSettingsItem,
              onTap: (context) => this.routes.openRow(context, row),
            ),
          ],
        ],
      ),
    );
  }
}

/// The label shared by the device row and appearance choices.
String _appearanceLabel(ThemeMode mode) => switch (mode) {
  ThemeMode.system => "System",
  ThemeMode.light => "Light",
  ThemeMode.dark => "Dark",
};

/// A card title or a quieter heading for a home's connections.
class _SettingsHeading extends StatelessWidget {
  const _SettingsHeading(this.text, {this.subdued = false});

  final String text;
  final bool subdued;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(14, 12, 14, 5),
    child: Semantics(
      header: true,
      child: WholeWords(
        this.text,
        style: context.fonts.fontUI.copyWith(
          color: this.subdued ? LxPalette.of(context).fgSecondary : null,
          fontSize: this.subdued ? Fonts.size100 : Fonts.size300,
          fontVariations: [context.fonts.weightSemiBold],
        ),
      ),
    ),
  );
}

/// One full-width Settings action that regains focus after it returns.
class _SettingsLine extends StatefulWidget {
  const _SettingsLine({
    super.key,
    required this.label,
    required this.onTap,
    this.value,
    this.leading,
    this.leadingSpace = false,
    this.trailing = LxIcons.chevronRight,
    this.inset = 14,
    this.warning = false,
    this.copy = false,
  });

  /// The action's visible and spoken name.
  final String label;

  /// The current choice or status, spoken after the label.
  final String? value;

  /// An optional icon before the label.
  final IconData? leading;

  /// Keeps labels lined up with other rows that have an icon.
  final bool leadingSpace;

  /// The affordance at the end of the row.
  final IconData? trailing;

  /// The horizontal padding inside the row.
  final double inset;

  /// Highlights the row and announces that it needs attention.
  final bool warning;

  /// Names the copy action alongside its icon where it fits.
  final bool copy;

  /// Performs the action or waits for the destination to close.
  final Future<void> Function(BuildContext) onTap;

  @override
  State<_SettingsLine> createState() => _SettingsLineState();
}

class _SettingsLineState extends State<_SettingsLine> {
  final FocusNode focus = FocusNode();
  bool opening = false;

  @override
  void dispose() {
    this.focus.dispose();
    super.dispose();
  }

  Future<void> open() async {
    if (this.opening) return;
    this.opening = true;
    try {
      await this.widget.onTap(this.context);
    } finally {
      this.opening = false;
      if (this.mounted) this.focus.requestFocus();
    }
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final label = this.widget.label;
    final value = this.widget.value;
    final semantics = [
      if (this.widget.warning) "Needs your attention",
      label,
      ?value,
    ].join(", ");
    final warning = this.widget.warning;
    // Beyond 1.5× the 14-point base size, give the label the copy word's space
    // and let the value use a line of its own.
    final largeText = MediaQuery.textScalerOf(context).scale(14) > 21;
    final address = AddressText.containsAddress(label);
    final box = RoundedRectangleBorder(
      borderRadius: BorderRadius.circular(LxRadius.r400),
      side: BorderSide(color: p.warning.withValues(alpha: 0.55)),
    );
    final line = Semantics(
      label: semantics,
      hint: this.widget.copy ? "Copy" : null,
      button: true,
      onTap: this.open,
      child: InkWell(
        focusNode: this.focus,
        onTap: this.open,
        excludeFromSemantics: true,
        child: ExcludeSemantics(
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 44),
            child: Padding(
              padding: EdgeInsets.symmetric(
                horizontal: this.widget.inset,
                vertical: 8,
              ),
              child: Row(
                spacing: Space.s200,
                children: [
                  if (this.widget.leading case final leading?)
                    Icon(leading, size: 16, color: warning ? p.warning : null)
                  else if (this.widget.leadingSpace && (!largeText || !address))
                    const SizedBox(width: 16),
                  Expanded(child: this.words(context, address, largeText)),
                  if (this.widget.trailing case final trailing?)
                    Icon(trailing, size: 16, color: p.fgSecondary),
                  if (this.widget.copy && !largeText) const Text("Copy"),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    return warning
        ? Material(
            color: Color.alphaBlend(
              p.warning.withValues(alpha: 0.12),
              p.background,
            ),
            shape: box,
            clipBehavior: Clip.antiAlias,
            child: line,
          )
        : line;
  }

  Widget words(BuildContext context, bool address, bool largeText) {
    final label = this.widget.label;
    final value = this.widget.value;
    final name = address ? AddressText(label) : WholeWords(label);
    if (value == null || value.isEmpty) return name;
    final quiet = TextStyle(color: LxPalette.of(context).fgSecondary);
    final valueAddress = AddressText.containsAddress(value);
    Widget detail({required bool stacked}) {
      final style = stacked && address
          ? quiet.copyWith(fontSize: Fonts.size100)
          : quiet;
      final align = stacked ? null : TextAlign.end;
      return valueAddress
          ? AddressText(value, style: style, textAlign: align)
          : WholeWords(value, style: style, textAlign: align);
    }

    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        final labelWidths = textWidths(context, label);
        final valueWidths = textWidths(context, value, style: quiet);
        final labelMin = address ? labelWidths.line : labelWidths.word;
        final valueMin = valueAddress
            ? valueWidths.line.ceilToDouble()
            : valueWidths.word;
        const gap = Space.s200;
        // A text lane under 245 points is too narrow to share with the value.
        if (width < 245 || largeText || labelMin + gap + valueMin > width) {
          return Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [name, detail(stacked: true)],
          );
        }
        final labelRoom = width - gap - valueMin;
        return Row(
          spacing: gap,
          children: [
            ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: address
                    ? labelRoom
                    : min(labelWidths.line, labelRoom),
              ),
              child: name,
            ),
            Expanded(
              child: Align(
                alignment: AlignmentDirectional.centerEnd,
                child: detail(stacked: false),
              ),
            ),
          ],
        );
      },
    );
  }
}

/// The Settings page shell with a pinned return control and scrollable body.
class _SettingsFrame extends StatelessWidget {
  const _SettingsFrame({
    required this.back,
    required this.title,
    required this.body,
    this.maxWidth = 720,
    this.titlePlace,
  });

  final String back;
  final String title;
  final List<Widget> body;
  final double maxWidth;
  final GlobalKey<_PlaceState>? titlePlace;

  @override
  Widget build(BuildContext context) {
    final titleStyle = context.fonts.fontHeadline.copyWith(
      fontSize: 24,
      fontVariations: [context.fonts.weightSemiBold],
    );
    final title = Semantics(
      header: true,
      child: AddressText.containsAddress(this.title)
          ? AddressText(
              this.title,
              maxHeight: MediaQuery.heightOf(context) / 2,
              style: titleStyle,
            )
          : WholeWords(this.title, style: titleStyle),
    );
    final content = SafeArea(
      child: FocusTraversalGroup(
        policy: WidgetOrderTraversalPolicy(),
        child: Padding(
          padding: EdgeInsets.symmetric(
            horizontal: MediaQuery.sizeOf(context).width >= _settingsWide
                ? 24
                : 16,
          ),
          child: Center(
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: this.maxWidth),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const SizedBox(height: Space.s300),
                  Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: TextButton(
                      onPressed: () => Navigator.of(context).pop(),
                      style: TextButton.styleFrom(
                        minimumSize: const Size(44, 44),
                        foregroundColor: LxPalette.of(context).fgSecondary,
                        padding: EdgeInsets.zero,
                      ),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          const Icon(LxIcons.chevronLeft, size: 18),
                          Flexible(child: Text(this.back)),
                        ],
                      ),
                    ),
                  ),
                  Expanded(
                    child: SingleChildScrollView(
                      padding: EdgeInsetsDirectional.only(
                        top: Space.s300,
                        bottom: Space.s600,
                        end: isDesktop ? Space.s400 : 0,
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        spacing: Space.s300,
                        children: [
                          if (this.titlePlace case final key?)
                            _Place(key: key, reveal: false, child: title)
                          else
                            title,
                          ...this.body,
                        ],
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
    return Scaffold(
      backgroundColor: LxPalette.of(context).background,
      body: isDesktop
          ? Actions(
              // Handle Escape inside the scaffold so a focused control can
              // dismiss its own editor or menu first.
              actions: {
                DismissIntent: CallbackAction<DismissIntent>(
                  onInvoke: (_) => Navigator.maybePop(context),
                ),
              },
              child: Focus(
                autofocus: true,
                skipTraversal: true,
                child: content,
              ),
            )
          : content,
    );
  }
}
