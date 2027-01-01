// What a home's connections to the user's mail, calendar and files and its
// connectors to services show: the steps and the flow that connect one, as
// an offer's card and Settings both show them, and each home's connections
// and connectors in Settings.

import 'dart:async' show Timer, unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddressConnectTarget,
        AnotherConnectTarget,
        ApprovalMode,
        AskAgainIntent,
        BrokenConnectionState,
        CompletingConnectState,
        ConnectConnectorIntent,
        ConnectFlowView,
        ConnectIntent,
        ConnectServiceSettingsItem,
        ConnectTarget,
        ConnectableProvider,
        ConnectedConnectionState,
        ConnectedConnectorStateView,
        ConnectionProvider,
        ConnectionSettingsItem,
        ConnectionView,
        ConnectorSettingsItem,
        ConnectorView,
        DisconnectIntent,
        DisconnectedConnectionState,
        DismissConnectionIntent,
        DrawnOpening,
        FailedConnectState,
        Grant,
        HomeView,
        Intent,
        ListedConnectorView,
        OpenConnectState,
        RejectedConnectState,
        RemoveConnectorIntent,
        RemovedConnectorStateView,
        SendMode,
        SettingsItem,
        SettingsView,
        SignInConnectorStateView,
        StartingConnectState,
        UnknownConnectionState;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:lexe_bot/connections.dart'
    show
        AddressStep,
        ConnectStep,
        Disclosed,
        ProviderStep,
        ServiceAbout,
        ServiceStep,
        Typed,
        chooses,
        disclosed,
        disconnectLines,
        disconnectedHere,
        firstAsked,
        flowLine,
        grantLabel,
        grantsLine,
        grantsPrompt,
        grantsWords,
        newAccount,
        nothingToConnect,
        offerLine,
        privacyPolicy,
        providerName,
        providersOf,
        saysEnded,
        sentence,
        startsAgain,
        stepTitle,
        untyped;
import 'package:lexe_bot/connectors.dart'
    show
        againStep,
        anotherStep,
        canConnectService,
        connectorLine,
        connectorSummary,
        listedStep,
        reachLine,
        removeLine,
        serverLine,
        serviceDoes,
        services,
        tokenAt,
        updateLine;
import 'package:lexe_bot/store.dart' show ClientStore, NewChatPicks;
import 'package:lexe_bot/style.dart'
    show Fonts, LxColors, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        AddressText,
        AppAlertDialog,
        ErrorLine,
        InCard,
        PartTitle,
        Spinner,
        WholeWords,
        smallButtonOf,
        textWidths;
import 'package:lexe_bot/widget/markdown.dart' show openLink;

/// A home's flow: busy while it starts, the way back to its sign-in while
/// it is open, each with Cancel, or how it ended. Nothing once it connected.
class ConnectFlowStatus extends StatefulWidget {
  ConnectFlowStatus({
    super.key,
    this.current,
    required this.home,
    required this.flow,
    required this.store,
  }) : revision = store.flowKey(home);

  final ValueGetter<bool>? current;
  final String home;
  final ConnectFlowView flow;
  final ClientStore store;
  final Object? revision;

  @override
  State<ConnectFlowStatus> createState() => _ConnectFlowStatusState();
}

enum _Copy { pending, copied, failed }

class _ConnectFlowStatusState extends State<ConnectFlowStatus> {
  Timer? expiry;
  _Copy? copyState;

  @override
  void initState() {
    super.initState();
    this.watchExpiry();
  }

  @override
  void didUpdateWidget(ConnectFlowStatus oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (this.current(oldWidget)) return;
    this.copyState = null;
    this.watchExpiry();
  }

  bool current(ConnectFlowStatus shown) =>
      this.mounted &&
      shown.revision != null &&
      shown.current?.call() != false &&
      this.widget.revision == shown.revision &&
      shown.store.flowKey(shown.home) == shown.revision;

  void watchExpiry() {
    this.expiry?.cancel();
    if (this.widget.flow.state case OpenConnectState(:final expiresAt)) {
      final left = expiresAt * 1000 - DateTime.now().millisecondsSinceEpoch;
      if (left > 0) {
        this.expiry = Timer(
          Duration(milliseconds: left),
          () => this.setState(() {}),
        );
      }
    }
  }

  @override
  void dispose() {
    this.expiry?.cancel();
    super.dispose();
  }

  Future<void> copy(ConnectFlowStatus shown) async {
    if (this.copyState == _Copy.pending || !this.current(shown)) return;
    final link = shown.store.signInLink(shown.home, shown.flow);
    if (link == null) return;

    this.setState(() => this.copyState = _Copy.pending);
    _Copy result;
    try {
      await Clipboard.setData(ClipboardData(text: link));
      result = _Copy.copied;
    } catch (_) {
      // Platform errors can include the link.
      result = _Copy.failed;
    }

    if (this.current(shown) &&
        shown.store.signInLink(shown.home, shown.flow) != null) {
      this.setState(() => this.copyState = result);
    }
  }

  void cancel(ConnectFlowStatus shown) {
    if (!this.current(shown) ||
        !shown.store.currentFlow(shown.home, shown.flow)) {
      return;
    }
    shown.store.dispatch(DismissConnectionIntent(home: shown.home));
    this.setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final shown = this.widget;
    final flow = shown.flow;
    final line = flowLine(flow);
    if (line == null ||
        !this.current(shown) ||
        !shown.store.currentFlow(shown.home, flow)) {
      return const SizedBox.shrink();
    }

    final style = _lineStyle(p);
    final said = switch (flow.state) {
      StartingConnectState() || CompletingConnectState() => Row(
        children: [
          const Spinner(),
          const SizedBox(width: Space.s200),
          Flexible(child: Text(line, style: style)),
        ],
      ),
      FailedConnectState() || RejectedConnectState() => ErrorLine(line),
      OpenConnectState() => Text(
        line,
        style: style.copyWith(
          color: p.foreground,
          fontVariations: [Fonts.weightMedium],
        ),
      ),
      _ => Text(line, style: style),
    };
    final active = shown.store.signInLink(shown.home, flow) != null;
    return Semantics(
      liveRegion: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          said,
          if (!startsAgain(flow))
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: Wrap(
                spacing: Space.s200,
                runSpacing: Space.s200,
                children: [
                  if (active) ...[
                    FilledButton(
                      onPressed: () {
                        if (this.current(shown)) {
                          unawaited(shown.store.openSignIn(shown.home, flow));
                        }
                      },
                      style: smallButtonOf(context),
                      child: const Text("Open the sign-in"),
                    ),
                    OutlinedButton(
                      onPressed: this.copyState == _Copy.pending
                          ? null
                          : () => unawaited(this.copy(shown)),
                      style: smallButtonOf(context),
                      child: const Text("Copy sign-in link"),
                    ),
                  ],
                  TextButton(
                    onPressed: () => this.cancel(shown),
                    style: smallButtonOf(context),
                    child: const Text("Cancel"),
                  ),
                ],
              ),
            ),
          if (active) ...[
            const SizedBox(height: Space.s200),
            Text("Paste only into your own browser.", style: style),
            if (this.copyState == _Copy.copied)
              Text("Sign-in link copied.", style: style),
            if (this.copyState == _Copy.failed)
              Text("Couldn't copy the sign-in link.", style: style),
          ],
        ],
      ),
    );
  }
}

/// The list of accounts and services gives way to a consent step.
/// Only approval starts the flow. Settings and chat cards keep the user's
/// entries on refusal.
class ConnectSteps extends StatelessWidget {
  ConnectSteps({
    super.key,
    this.current,
    required this.home,
    this.view,
    required this.settings,
    this.providers = const [],
    this.services,
    required this.step,
    this.asked = _firstAsked,
    this.tick,
    required this.show,
    required this.store,
    this.firstChat,
    this.reveal = false,
  }) : revision = store.flowKey(home);

  final ValueGetter<bool>? current;
  final String home;
  final Object? revision;

  /// The home as the client shows it, which says where a service's token is
  /// made, if it knows the home.
  final HomeView? view;

  /// The account's settings, for what the agent can do and when it asks.
  final SettingsView? settings;
  final List<ConnectableProvider> providers;

  /// The services to list, null where the home connects none.
  final List<ListedConnectorView>? services;
  final ConnectStep? step;

  /// What a provider's step ticks.
  final List<Grant> Function(ProviderStep step) asked;
  final void Function(ProviderStep step, Grant grant, bool on)? tick;
  final ValueChanged<ConnectStep?> show;
  final ClientStore store;

  /// Only the opening's connect line supplies this. Read the picks at
  /// approval, but keep them in the composer until a chat actually opens.
  final ({DrawnOpening opening, ValueGetter<NewChatPicks> picks})? firstChat;

  /// Whether a step scrolls its buttons into view as it opens, as in a chat,
  /// where it may open below what shows, or under a phone's keyboard. Else it
  /// stays where the list was.
  final bool reveal;

  static List<Grant> _firstAsked(ProviderStep step) => firstAsked(step.grants);

  bool start(
    Intent intent,
    bool autoOpen,
    ConnectStep Function(String why) refused,
  ) {
    if (this.revision == null ||
        this.revision != this.store.flowKey(this.home) ||
        this.current?.call() == false ||
        this.store.isClosed) {
      return false;
    }
    this.show(null);
    this.store.connect(
      intent,
      this.firstChat == null
          ? (error) => this.show(refused(sentence(error.message)))
          : null,
      autoOpen: autoOpen,
    );
    return true;
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final step = this.step;
    final title = step == null ? newAccount : stepTitle(step);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Semantics(
          header: true,
          child: AddressText(
            title,
            style: Fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size200,
              fontVariations: [Fonts.weightMedium],
              height: 1.25,
            ),
          ),
        ),
        const SizedBox(height: Space.s200),
        switch (step) {
          null => this.list(),
          final ProviderStep provider => this.providerStep(p, provider),
          final ServiceStep service => this.serviceStep(service),
          final AddressStep address => this.serviceStep(address),
        },
      ],
    );
  }

  /// The rows that each open a step.
  Widget list() {
    final services = this.services;
    return _Box(
      rows: [
        for (final ConnectableProvider(:provider, :grants) in this.providers)
          _ListRow(
            name: providerName(provider),
            line: grantsLine(provider, grants),
            action: "Connect",
            label: "Connect a ${providerName(provider)} account",
            press: () =>
                this.show(ProviderStep(provider: provider, grants: grants)),
          ),
        if (services != null) ...[
          for (final service in services)
            _ListRow(
              name: service.name,
              line: reachLine(service),
              action: "Connect",
              label: "Connect ${service.name}",
              press: () => this.show(listedStep(service)),
            ),
          _ListRow(
            name: "Another service",
            line: "Paste the address of its MCP server",
            action: "Add",
            label: "Add a service by its address",
            press: () => this.show(const AddressStep()),
          ),
        ],
      ],
    );
  }

  /// A provider's step: a row per grant, ticked as asked where the user
  /// chooses.
  Widget providerStep(LxPalette p, ProviderStep step) {
    final tick = chooses(step) ? this.tick : null;
    final asking = chooses(step) ? this.asked(step) : step.grants;
    return _Step(
      key: ObjectKey(step),
      box: _Box(
        rows: [
          if (grantsPrompt(step) case final prompt?)
            Text(prompt, style: _lineStyle(p)),
          for (final grant in step.grants)
            _GrantRow(
              provider: step.provider,
              grant: grant,
              line: offerLine(grant, this.settings),
              ticked: tick == null ? null : asking.contains(grant),
              tick: tick == null ? null : (on) => tick(step, grant, on),
            ),
        ],
      ),
      reveal: this.reveal,
      refused: step.refused,
      agree: asking.isEmpty
          ? null
          : (autoOpen) {
              final picks = this.firstChat?.picks();
              return this.start(
                ConnectIntent(
                  home: this.home,
                  provider: step.provider,
                  grants: asking,
                  opening: this.firstChat?.opening,
                  firstChatModel: picks?.model,
                  firstChatEffort: picks?.effort,
                  firstChatNamesEffort: picks?.namesEffort ?? false,
                ),
                autoOpen,
                (why) => ProviderStep(
                  provider: step.provider,
                  grants: step.grants,
                  again: step.again,
                  changesGrants: step.changesGrants,
                  refused: why,
                ),
              );
            },
      cancel: () => this.show(null),
    );
  }

  /// A service's step, or a server's by its address.
  Widget serviceStep(ConnectStep step) => _ServiceForm(
    // A step opened in another's place, as by Sign in again, starts anew.
    key: ObjectKey(step),
    home: this.home,
    step: step,
    does: serviceDoes(
      step is ServiceStep ? step : null,
      this.view,
      this.settings,
    ),
    tokenAt: tokenAt(step, this.view),
    reveal: this.reveal,
    start: this.start,
    cancel: () => this.show(null),
  );
}

/// The steps' box, the same in both: `rows`, ruled apart.
class _Box extends StatelessWidget {
  const _Box({required this.rows});

  final List<Widget> rows;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    // A Material of its own, so that a row's ink keeps to its corners.
    return Material(
      type: MaterialType.transparency,
      shape: RoundedRectangleBorder(
        side: BorderSide(color: p.border),
        borderRadius: BorderRadius.circular(LxRadius.r300),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final (i, row) in this.rows.indexed) ...[
            if (i > 0) Divider(height: 1, thickness: 1, color: p.border),
            // All of a row to tap takes the tap, so it pads itself.
            if (row is _GrantRow)
              row
            else
              Padding(padding: _Box.padding, child: row),
          ],
        ],
      ),
    );
  }

  /// Each row's, in both steps.
  static const EdgeInsets padding = EdgeInsets.symmetric(
    horizontal: Space.s400,
    vertical: Space.s300,
  );
}

/// A row of the list: a provider or a service, what it connects, and its
/// `action`, which a screen reader says as `label`.
class _ListRow extends StatelessWidget {
  const _ListRow({
    required this.name,
    required this.line,
    required this.action,
    required this.label,
    required this.press,
  });

  final String name;
  final String line;
  final String action;
  final String label;
  final VoidCallback press;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return OverflowBar(
      alignment: MainAxisAlignment.spaceBetween,
      spacing: Space.s300,
      overflowSpacing: Space.s200,
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(this.name, style: _nameStyle(p)),
            Text(this.line, style: _lineStyle(p)),
          ],
        ),
        OutlinedButton(
          onPressed: this.press,
          style: smallButtonOf(context),
          child: Text(this.action, semanticsLabel: this.label),
        ),
      ],
    );
  }
}

/// A step, in the list's place: its `box`, then what every connection gives
/// and who gets it, why the client refused it once sent, and its buttons,
/// "Agree and continue" while it can `agree`.
class _Step extends StatefulWidget {
  const _Step({
    super.key,
    this.byToken = false,
    required this.box,
    required this.reveal,
    required this.refused,
    required this.agree,
    required this.cancel,
  });

  final Widget box;
  final bool reveal;
  final String? refused;
  final bool byToken;

  /// True if the approval was sent. The input may change before a redraw.
  final bool Function(bool autoOpen)? agree;
  final VoidCallback cancel;

  @override
  State<_Step> createState() => _StepState();
}

class _StepState extends State<_Step> {
  final GlobalKey buttons = GlobalKey();
  bool anotherBrowser = false;
  bool finished = false;

  @override
  void didUpdateWidget(_Step oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (this.widget.byToken) this.anotherBrowser = false;
  }

  void finish(VoidCallback action) {
    if (!this.mounted || this.finished) return;
    this.finished = true;
    action();
  }

  void submit(bool Function(bool) agree) {
    this.finish(() {
      this.finished = agree(!this.anotherBrowser);
    });
  }

  @override
  void initState() {
    super.initState();
    if (!this.widget.reveal) return;
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => this.buttons.currentContext?.findRenderObject()?.showOnScreen(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final agree = this.widget.agree;
    final cancel = this.widget.cancel;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        this.widget.box,
        for (final line in disclosed)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: _DisclosedLine(line),
          ),
        Align(
          alignment: Alignment.centerLeft,
          child: TextButton(
            onPressed: () => unawaited(openLink(privacyPolicy)),
            style: TextButton.styleFrom(
              foregroundColor: p.link,
              padding: EdgeInsets.zero,
              minimumSize: const Size(0, 36),
            ),
            child: const Text("Privacy policy"),
          ),
        ),
        if (!this.widget.byToken)
          Material(
            type: MaterialType.transparency,
            child: CheckboxListTile(
              value: this.anotherBrowser,
              onChanged: (on) =>
                  this.setState(() => this.anotherBrowser = on ?? false),
              title: Text("Use another browser", style: _lineStyle(p)),
              controlAffinity: ListTileControlAffinity.leading,
              contentPadding: EdgeInsets.zero,
              dense: true,
              minTileHeight: InCard.of(context) ? 44 : null,
            ),
          ),
        if (this.widget.refused case final why?)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: Semantics(liveRegion: true, child: ErrorLine(why)),
          ),
        Padding(
          key: this.buttons,
          padding: const EdgeInsets.only(top: Space.s200),
          child: Wrap(
            spacing: Space.s200,
            runSpacing: Space.s200,
            children: [
              FilledButton(
                onPressed: agree == null ? null : () => this.submit(agree),
                style: smallButtonOf(context),
                child: const Text("Agree and continue"),
              ),
              TextButton(
                onPressed: () => this.finish(cancel),
                style: smallButtonOf(context),
                child: const Text("Cancel"),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

/// A bulleted line under a step's box. Its bullet moves into the text where
/// the column beside it would split a word.
class _DisclosedLine extends StatelessWidget {
  const _DisclosedLine(this.line);

  final Disclosed line;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final style = _lineStyle(p);
    final bold = _boldStyle(p);
    final line = this.line;
    const bullet = "•";
    Widget words({String before = ""}) => Text.rich(
      TextSpan(
        children: [
          TextSpan(text: "$before${line.before}"),
          TextSpan(text: line.bold, style: bold),
          TextSpan(text: line.after),
        ],
      ),
      style: style,
    );
    return LayoutBuilder(
      builder: (context, room) {
        final mark = textWidths(context, bullet, style: style).line;
        // Bold's the wider, so none of the line's words is wider than this.
        final beside = _fitsWords(context, room.maxWidth - mark - Space.s200, [
          ("${line.before}${line.bold}${line.after}", style.merge(bold)),
        ]);
        if (!beside) return words(before: "$bullet ");
        return Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(bullet, style: style),
            const SizedBox(width: Space.s200),
            Expanded(child: words()),
          ],
        );
      },
    );
  }
}

/// Whether each text's longest word fits on a line `width` points wide.
bool _fitsWords(
  BuildContext context,
  double width,
  List<(String, TextStyle)> texts,
) => texts.every((text) {
  final (words, style) = text;
  return textWidths(context, words, style: style).word.ceil() <= width;
});

/// A grant in a step's box: its tick where the user chooses, its icon and
/// name, and what the agent may do with it, once known. The words go under
/// the tick and the icon where the column beside them would split a word. The
/// whole row ticks.
class _GrantRow extends StatelessWidget {
  const _GrantRow({
    required this.provider,
    required this.grant,
    required this.line,
    required this.ticked,
    required this.tick,
  });

  final ConnectionProvider provider;
  final Grant grant;

  /// What the agent may do with it, once known.
  final String? line;

  /// Whether it is ticked, or null where the user has no choice.
  final bool? ticked;
  final ValueChanged<bool>? tick;

  /// A tick's size, at the least density, and the icon's.
  static const double tickSize = 24;
  static const double iconSize = 16;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final ticked = this.ticked;
    final tick = this.tick;
    final line = this.line;
    final icon = switch (this.grant) {
      Grant.mail => LxIcons.mail,
      Grant.calendar => LxIcons.calendar,
      Grant.files => LxIcons.folder,
    };
    final name = grantLabel(this.provider, this.grant);
    final marks = [
      if (ticked != null) ...[
        Checkbox(
          value: ticked,
          onChanged: tick == null ? null : (on) => tick(on ?? false),
          materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
          visualDensity: const VisualDensity(
            horizontal: VisualDensity.minimumDensity,
            vertical: VisualDensity.minimumDensity,
          ),
        ),
        const SizedBox(width: Space.s200),
      ],
      Icon(icon, size: iconSize, color: p.fgSecondary),
      const SizedBox(width: Space.s200),
    ];
    final marksWidth =
        (ticked != null ? tickSize + Space.s200 : 0.0) + iconSize + Space.s200;
    final row = LayoutBuilder(
      builder: (context, room) {
        final beside = _fitsWords(context, room.maxWidth - marksWidth, [
          (name, _nameStyle(p)),
          if (line != null) (line, _lineStyle(p)),
        ]);
        final said = WholeWords(name, style: _nameStyle(p));
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                ...marks,
                if (beside) Expanded(child: said),
              ],
            ),
            if (!beside) said,
            // Under the name.
            if (line != null)
              Padding(
                padding: EdgeInsets.only(left: beside ? marksWidth : 0),
                child: WholeWords(line, style: _lineStyle(p)),
              ),
          ],
        );
      },
    );
    final padded = Padding(padding: _Box.padding, child: row);
    if (ticked == null || tick == null) return padded;
    return MergeSemantics(
      child: InkWell(onTap: () => tick(!ticked), child: padded),
    );
  }
}

/// A service's step, or a server's by its address: what the agent reaches
/// through it, or the address and name the user types, and a pasted API
/// token where its server takes one, as `tokenAt` says. "Agree and
/// continue", or Enter in a field, `start`s its flow, by the token if there
/// is one, else by a sign-in.
class _ServiceForm extends StatefulWidget {
  const _ServiceForm({
    super.key,
    required this.home,
    required this.step,
    required this.does,
    required this.tokenAt,
    required this.reveal,
    required this.start,
    required this.cancel,
  });

  final String home;

  /// A [ServiceStep] or an [AddressStep].
  final ConnectStep step;
  final String does;

  /// Where the user makes a token that its server takes, `""` where nobody
  /// says, or null where the step takes none.
  final String? tokenAt;
  final bool reveal;
  final bool Function(
    Intent intent,
    bool autoOpen,
    ConnectStep Function(String) refused,
  )
  start;
  final VoidCallback cancel;

  @override
  State<_ServiceForm> createState() => _ServiceFormState();
}

class _ServiceFormState extends State<_ServiceForm> {
  final GlobalKey accountNameKey = GlobalKey();
  final GlobalKey<_StepState> stepKey = GlobalKey<_StepState>();
  late final Typed typed = switch (this.widget.step) {
    ServiceStep(:final typed) || AddressStep(:final typed) => typed,
    ProviderStep() => untyped,
  };
  late final TextEditingController url = TextEditingController(
    text: this.typed.url,
  );
  late final TextEditingController name = TextEditingController(
    text: this.typed.name,
  );
  late final TextEditingController token = TextEditingController(
    text: this.typed.token,
  );

  /// "Use an API token instead", which focus goes back to from the token's
  /// field.
  final FocusNode byTokenButton = FocusNode();

  /// What "Agree and continue" waits on.
  late final Listenable fields = Listenable.merge([
    this.url,
    this.name,
    this.token,
  ]);

  /// Whether the user chose to paste a token in place of a sign-in.
  late bool byToken = this.typed.token != null;

  @override
  void initState() {
    super.initState();
    if (this.widget.step case ServiceStep(
      asksAccountName: true,
      refused: String(),
    )) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        final field = this.accountNameKey.currentContext;
        if (field != null) unawaited(Scrollable.ensureVisible(field));
      });
    }
  }

  @override
  void dispose() {
    this.url.dispose();
    this.name.dispose();
    this.token.dispose();
    this.byTokenButton.dispose();
    super.dispose();
  }

  /// What "Agree and continue" sends, once the step has what it needs.
  ConnectConnectorIntent? get intent {
    final token = this.byToken ? this.token.text : null;
    if (token != null && token.trim().isEmpty) return null;
    final name = this.name.text.trim();
    final ConnectTarget? target = switch (this.widget.step) {
      ServiceStep(target: AnotherConnectTarget(:final connector, name: "")) =>
        name.isEmpty
            ? null
            : AnotherConnectTarget(connector: connector, name: name),
      ServiceStep(:final target) => target,
      _ => this.address,
    };
    if (target == null) return null;
    return ConnectConnectorIntent(
      home: this.widget.home,
      target: target,
      token: token,
    );
  }

  /// The server whose address is typed, if one is.
  AddressConnectTarget? get address {
    final url = this.url.text.trim();
    final name = this.name.text.trim();
    if (url.isEmpty) return null;
    return AddressConnectTarget(url: url, name: name.isEmpty ? null : name);
  }

  // Enter can precede the frame that enables the button.
  void submit(String _) {
    this.stepKey.currentState?.submit(this.agree);
  }

  /// Starts its flow, if the step has what it needs; a refusal opens the
  /// step again with what is typed now.
  bool agree(bool autoOpen) {
    final (intent, step) = (this.intent, this.widget.step);
    if (intent == null) return false;
    // The step closes as it is sent, so a refusal opens a new one.
    final Typed typed = (
      url: this.url.text,
      name: this.name.text,
      token: this.byToken ? this.token.text : null,
    );
    return this.widget.start(
      intent,
      autoOpen,
      (why) => switch (step) {
        ServiceStep(:final target, :final about, :final tokens) => ServiceStep(
          target: target,
          about: about,
          tokens: tokens,
          typed: typed,
          refused: why,
        ),
        _ => AddressStep(typed: typed, refused: why),
      },
    );
  }

  /// Chooses a pasted token, whose field takes focus, or a sign-in, whose
  /// button takes it back.
  void useToken(bool on) {
    this.setState(() {
      this.byToken = on;
      if (!on) this.token.clear();
    });
    if (on) return;
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => this.byTokenButton.requestFocus(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final tokenAt = this.widget.tokenAt;
    final step = this.widget.step;
    final namesAccount = step is ServiceStep && step.asksAccountName;
    final refused = step.refused;
    final box = _Box(
      rows: [
        if (step case ServiceStep(:final about))
          _ServiceRow(about: about, does: this.widget.does)
        else
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              TextField(
                controller: this.url,
                keyboardType: TextInputType.url,
                textInputAction: TextInputAction.go,
                onSubmitted: this.submit,
                autocorrect: false,
                enableSuggestions: false,
                decoration: const InputDecoration(
                  labelText: "Address",
                  hintText: "https://mcp.example.com",
                  helperText:
                      "Only add a server you trust. Your agent reads whatever "
                      "it sends back and may act on it. Don't put a password "
                      "or key in the address: use an API token.",
                  helperMaxLines: 4,
                ),
              ),
              const SizedBox(height: Space.s300),
              TextField(
                controller: this.name,
                textInputAction: TextInputAction.go,
                onSubmitted: this.submit,
                decoration: const InputDecoration(
                  labelText: "Name",
                  hintText: "Optional",
                  helperText: "Leave empty to name it after its address.",
                  helperMaxLines: 2,
                ),
              ),
              const SizedBox(height: Space.s300),
              Text(this.widget.does, style: _lineStyle(p)),
            ],
          ),
        if (namesAccount)
          Column(
            key: this.accountNameKey,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Space.s100,
            children: [
              MergeSemantics(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: Space.s100,
                  children: [
                    Text("Account name", style: _lineStyle(p)),
                    TextField(
                      controller: this.name,
                      textInputAction: TextInputAction.go,
                      onSubmitted: this.submit,
                    ),
                  ],
                ),
              ),
              if (refused != null)
                Semantics(liveRegion: true, child: ErrorLine(refused)),
            ],
          ),
        if (tokenAt != null) this.tokenRow(tokenAt),
      ],
    );
    return ListenableBuilder(
      listenable: this.fields,
      builder: (context, _) => _Step(
        key: this.stepKey,
        byToken: this.byToken,
        box: box,
        reveal: this.widget.reveal,
        refused: namesAccount ? null : refused,
        agree: this.intent == null ? null : this.agree,
        cancel: this.widget.cancel,
      ),
    );
  }

  /// The way to paste a token, or once the user chose to, its field and the
  /// way back to a sign-in; `at` says where to make one.
  Widget tokenRow(String at) {
    if (!this.byToken) {
      return Align(
        alignment: Alignment.centerLeft,
        child: TextButton(
          focusNode: this.byTokenButton,
          onPressed: () => this.useToken(true),
          style: smallButtonOf(this.context),
          child: const Text("Use an API token instead"),
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // Not a login: nothing is to offer to keep it, or to learn it.
        TextField(
          controller: this.token,
          autofocus: true,
          obscureText: true,
          autocorrect: false,
          enableSuggestions: false,
          enableIMEPersonalizedLearning: false,
          autofillHints: null,
          keyboardType: TextInputType.visiblePassword,
          textInputAction: TextInputAction.go,
          onSubmitted: this.submit,
          decoration: InputDecoration(
            labelText: "API token",
            helperText: at.isEmpty
                ? "Use this if the service gave you a token in place of a "
                      "sign-in page."
                : at,
            helperMaxLines: 3,
          ),
        ),
        Align(
          alignment: Alignment.centerLeft,
          child: TextButton(
            onPressed: () => this.useToken(false),
            style: smallButtonOf(this.context),
            child: const Text("Sign in instead"),
          ),
        ),
      ],
    );
  }
}

/// A service in its step: its name, where its server is and who runs it,
/// and what the agent reaches through it.
class _ServiceRow extends StatelessWidget {
  const _ServiceRow({required this.about, required this.does});

  final ServiceAbout about;
  final String does;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(this.about.name, style: _nameStyle(p)),
        if (serverLine(this.about) case final server?)
          AddressText(server, host: this.about.host, style: _lineStyle(p)),
        Padding(
          padding: const EdgeInsets.only(top: Space.s100),
          child: Text(this.does, style: _lineStyle(p)),
        ),
      ],
    );
  }
}

/// A name in the steps' box: a provider's, a service's or a grant's.
TextStyle _nameStyle(LxPalette p) => Fonts.fontUI.copyWith(
  color: p.foreground,
  fontSize: Fonts.size200,
  fontVariations: [Fonts.weightMedium],
  height: 1.35,
);

/// A quiet line in the steps' box, and under it.
TextStyle _lineStyle(LxPalette p) => Fonts.fontUI.copyWith(
  color: p.fgSecondary,
  fontSize: Fonts.size200,
  height: 1.35,
);

/// The words that matter in a line under the step's box.
TextStyle _boldStyle(LxPalette p) =>
    TextStyle(color: p.foreground, fontVariations: [Fonts.weightSemiBold]);

/// A home's connections and connectors, under it in Settings: each with
/// what its state lets the user do, the home's flow, and the steps that
/// connect a new account at each provider the home connects at, or a
/// service. With nothing to show, a line says so, as one does of a home too
/// old to connect services. Connect again, or Sign in again, opens the step
/// before its sign-in in the new account's place.
class HomeConnections extends StatefulWidget {
  const HomeConnections({
    super.key,
    required this.home,
    required this.settings,
    required this.store,
    this.selection,
  });

  final HomeView home;

  /// As [ConnectSteps.settings].
  final SettingsView? settings;
  final ClientStore store;

  /// Shows one connection, one connector or the offers when opened from
  /// its overview row. Without a selection, shows all of them.
  final SettingsItem? selection;

  @override
  State<HomeConnections> createState() => _HomeConnectionsState();
}

class _HomeConnectionsState extends State<HomeConnections> {
  /// What the user ticked at each provider, once they tick there.
  final Map<ConnectionProvider, List<Grant>> ticked = {};

  /// The step before a sign-in, while it shows.
  ConnectStep? step;

  /// Shows `step`, unless Settings closed since, as before a refusal. A step
  /// that opens takes away how the home's last flow ended.
  void show(ConnectStep? step) {
    if (!this.mounted) return;
    final home = this.widget.home;
    if (step != null && saysEnded(home.connect.flow)) {
      this.widget.store.dispatch(DismissConnectionIntent(home: home.id));
    }
    this.setState(() => this.step = step);
  }

  /// What a provider's step ticks.
  List<Grant> asked(ProviderStep step) =>
      this.ticked[step.provider] ?? firstAsked(step.grants);

  void tick(ProviderStep step, Grant grant, bool on) {
    final was = this.asked(step);
    this.setState(
      () => this.ticked[step.provider] = [
        for (final g in step.grants)
          if (g == grant ? on : was.contains(g)) g,
      ],
    );
  }

  VoidCallback? change(
    ConnectionView connection,
    List<ConnectableProvider>? providers,
  ) {
    final offer = providers
        ?.where((offer) => offer.provider == connection.provider)
        .firstOrNull;
    if (offer == null || offer.grants.isEmpty) return null;
    return () {
      this.ticked[connection.provider] = offer.grants
          .where(connection.grants.contains)
          .toList();
      this.show(
        ProviderStep(
          provider: connection.provider,
          grants: offer.grants,
          again: connection.address,
          changesGrants: true,
        ),
      );
    };
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final home = this.widget.home;
    final flow = home.connect.flow;
    final secondary = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
    final (providers, why) = providersOf(home);
    final selection = this.widget.selection;
    final offers = selection == null || selection is ConnectServiceSettingsItem;
    final connections = switch (selection) {
      ConnectionSettingsItem(:final connection) => home.connections.where(
        (entry) => entry.id == connection,
      ),
      null => home.connections,
      _ => const <ConnectionView>[],
    };
    final connectors = switch (selection) {
      ConnectorSettingsItem(:final connector) => home.connectors.where(
        (entry) => entry.id == connector,
      ),
      null => home.connectors,
      _ => const <ConnectorView>[],
    };
    final listed = services(home);
    final starts = startsAgain(flow);
    final canConnect = canConnectService(home);
    final another = home.connect.anotherConnector == true;
    final nothing =
        home.connections.isEmpty &&
        providers != null &&
        providers.isEmpty &&
        listed == null &&
        why == null;

    return Padding(
      padding: InCard.margin(
        context,
        const EdgeInsets.fromLTRB(48, 0, Space.s200, Space.s300),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (selection == null) const PartTitle("Connections"),
          for (final connection in connections)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: _Connection(
                home: home.id,
                connection: connection,
                change: selection is ConnectionSettingsItem && starts
                    ? this.change(connection, providers)
                    : null,
                connectAgain:
                    starts &&
                        (providers?.any(
                              (offer) => offer.provider == connection.provider,
                            ) ??
                            false)
                    ? () {
                        this.ticked[connection.provider] = connection.grants;
                        this.show(
                          ProviderStep(
                            provider: connection.provider,
                            grants: connection.grants,
                            again: connection.address,
                          ),
                        );
                      }
                    : null,
                dispatch: this.widget.store.dispatch,
              ),
            ),
          for (final connector in connectors)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: _Connector(
                home: home.id,
                connector: connector,
                settings: this.widget.settings,
                signInAgain:
                    canConnect && connector.state is SignInConnectorStateView
                    ? () => this.show(againStep(connector))
                    : null,
                addAnother:
                    canConnect &&
                        another &&
                        connector.state is ConnectedConnectorStateView
                    ? () => this.show(anotherStep(connector))
                    : null,
                dispatch: this.widget.store.dispatch,
              ),
            ),
          if (flow != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: ConnectFlowStatus(
                home: home.id,
                flow: flow,
                store: this.widget.store,
              ),
            ),
          if (starts && why != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Text(why, style: secondary),
            ),
          if (starts &&
              (this.step != null ||
                  (offers &&
                      ((providers?.isNotEmpty ?? false) || listed != null))))
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: ConnectSteps(
                home: home.id,
                view: home,
                settings: this.widget.settings,
                providers: providers ?? const [],
                services: listed,
                step: this.step,
                asked: this.asked,
                tick: this.tick,
                show: this.show,
                store: this.widget.store,
              ),
            ),
          if (offers && nothing)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Text(nothingToConnect(home.name), style: secondary),
            ),
          if (updateLine(home) case final update? when starts)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Text(update, style: secondary),
            ),
        ],
      ),
    );
  }
}

/// A connection: its address, provider and grants, and by its state, what
/// the user can do with it.
class _Connection extends StatelessWidget {
  const _Connection({
    required this.home,
    required this.connection,
    required this.connectAgain,
    required this.change,
    required this.dispatch,
  });

  final String home;
  final ConnectionView connection;

  /// Opens the step before a sign-in that connects it again: a broken
  /// connection's "Connect again", while the home can start a flow at its
  /// provider.
  final VoidCallback? connectAgain;

  /// Opens the provider step to change this account's grants.
  final VoidCallback? change;
  final ValueChanged<Intent> dispatch;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final connection = this.connection;
    final provider = connection.provider;
    final secondary = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );

    final disconnect = OutlinedButton(
      onPressed: () =>
          confirmDisconnect(context, this.home, connection, this.dispatch),
      style: smallButtonOf(context),
      child: const Text("Disconnect"),
    );
    final (Widget? said, List<Widget> buttons) = switch (connection.state) {
      ConnectedConnectionState() => (
        null,
        [
          if (this.change case final change?)
            OutlinedButton(
              onPressed: change,
              style: smallButtonOf(context),
              child: const Text("Change"),
            ),
          disconnect,
        ],
      ),
      BrokenConnectionState(:final why) => (
        ErrorLine(sentence(why)),
        [
          if (this.connectAgain case final connectAgain?)
            OutlinedButton(
              onPressed: connectAgain,
              style: smallButtonOf(context),
              child: const Text("Connect again"),
            ),
          disconnect,
        ],
      ),
      DisconnectedConnectionState(revoked: true) => (
        WholeWords("Disconnected", style: secondary),
        const <Widget>[],
      ),
      DisconnectedConnectionState() => (
        Text(
          disconnectedHere(provider, link: connection.revokeAt != null),
          style: secondary,
        ),
        [
          if (connection.revokeAt case final revokeAt?)
            TextButton(
              onPressed: () => unawaited(openLink(revokeAt)),
              style: TextButton.styleFrom(
                foregroundColor: p.link,
                padding: EdgeInsets.zero,
                minimumSize: const Size(0, 36),
              ),
              child: Text("Remove lexe.bot at ${providerName(provider)}"),
            ),
        ],
      ),
      UnknownConnectionState() => (
        Text("Update lexe.bot to see this connection.", style: secondary),
        const <Widget>[],
      ),
    };

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        AddressText(
          connection.address,
          style: Fonts.fontUI.copyWith(
            fontSize: Fonts.size200,
            fontVariations: [Fonts.weightMedium],
          ),
        ),
        Text(
          "${providerName(provider)} · ${grantsWords(connection.grants)}",
          style: secondary,
        ),
        if (said != null)
          Padding(
            padding: const EdgeInsets.only(top: Space.s100),
            child: said,
          ),
        if (buttons.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: Wrap(
              spacing: Space.s200,
              runSpacing: Space.s200,
              children: buttons,
            ),
          ),
      ],
    );
  }
}

/// A connector: its name, host and tools, each tool allowed always with Ask
/// again, and by its state, what the user can do with it.
class _Connector extends StatelessWidget {
  const _Connector({
    required this.home,
    required this.connector,
    required this.settings,
    required this.signInAgain,
    required this.addAnother,
    required this.dispatch,
  });

  final String home;
  final ConnectorView connector;
  final SettingsView? settings;

  /// Opens the step that signs in to this account again.
  final VoidCallback? signInAgain;

  /// Opens the step that names and connects another account.
  final VoidCallback? addAnother;
  final ValueChanged<Intent> dispatch;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final connector = this.connector;
    final secondary = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
    final approvalStyle = secondary.copyWith(fontSize: Fonts.size100);
    final sendMode = connector.listed == null
        ? SendMode.ask
        : this.settings?.send.mode;
    final line = connectorLine(connector);
    final signIn = connector.state is SignInConnectorStateView;
    final kept = connector.state is! RemovedConnectorStateView;
    final name = connector.name;
    final disconnect = connector.removing ? "Disconnecting" : "Disconnect";
    final buttons = [
      if (this.addAnother != null)
        OutlinedButton(
          onPressed: this.addAnother,
          style: smallButtonOf(context),
          child: const Text("Add another account"),
        ),
      if (this.signInAgain != null)
        OutlinedButton(
          onPressed: this.signInAgain,
          style: smallButtonOf(context),
          child: Text(
            "Sign in again",
            semanticsLabel: "Sign in to $name again",
          ),
        ),
      if (kept)
        OutlinedButton(
          onPressed: connector.removing
              ? null
              : () =>
                    confirmRemove(context, this.home, connector, this.dispatch),
          style: smallButtonOf(context),
          child: Text(
            connector.removing ? "$disconnect…" : disconnect,
            semanticsLabel: "$disconnect $name",
          ),
        ),
    ];

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        AddressText(
          name,
          host: connector.host,
          style: Fonts.fontUI.copyWith(
            fontSize: Fonts.size200,
            fontVariations: [Fonts.weightMedium],
          ),
        ),
        AddressText(
          connectorSummary(connector),
          host: connector.host,
          style: secondary,
        ),
        if (line != null)
          Padding(
            padding: const EdgeInsets.only(top: Space.s100),
            child: signIn
                ? ErrorLine(line)
                : WholeWords(line, style: secondary),
          ),
        if (kept &&
            sendMode == SendMode.auto &&
            connector.tools.any((tool) => tool.alwaysAsks))
          Padding(
            padding: const EdgeInsets.only(top: Space.s100),
            child: Text(
              this.settings?.mode == ApprovalMode.ask
                  ? "For new chat requests, the agent asks before "
                        "sending. Routines set to go ahead without "
                        "asking can still send with eligible tools."
                  : "For new chat requests and routine runs, the "
                        "agent can send without asking if the tool "
                        "supports it.",
              style: approvalStyle,
            ),
          ),
        if (kept)
          for (final group in connector.toolGroups)
            ExpansionTile(
              key: ValueKey(group.kind),
              title: Text(group.heading, style: secondary),
              minTileHeight: 44,
              dense: true,
              tilePadding: EdgeInsets.zero,
              childrenPadding: const EdgeInsets.only(bottom: Space.s200),
              expandedAlignment: AlignmentDirectional.topStart,
              expandedCrossAxisAlignment: CrossAxisAlignment.start,
              shape: const Border(),
              collapsedShape: const Border(),
              children: [
                for (final tool in connector.tools.where(
                  (tool) => tool.kind == group.kind,
                ))
                  Wrap(
                    spacing: Space.s200,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      Text(tool.title ?? tool.name, style: secondary),
                      if (tool.alwaysAsks)
                        Text(
                          sendMode == SendMode.ask
                              ? "Always asks first"
                              : "‘Always allow’ unavailable",
                          style: approvalStyle,
                        )
                      else if (tool.alwaysAllowed) ...[
                        Text("Always allowed", style: approvalStyle),
                        TextButton(
                          onPressed: () => this.dispatch(
                            AskAgainIntent(
                              home: this.home,
                              connector: connector.id,
                              tool: tool.name,
                            ),
                          ),
                          style: TextButton.styleFrom(
                            foregroundColor: p.link,
                            padding: EdgeInsets.zero,
                            minimumSize: const Size(0, 36),
                          ),
                          child: Text(
                            "Ask again",
                            semanticsLabel:
                                "Ask again before ${tool.title ?? tool.name}",
                          ),
                        ),
                      ] else if (tool.asks)
                        Text("Asks first", style: approvalStyle),
                    ],
                  ),
              ],
            ),
        if (buttons.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: Wrap(
              spacing: Space.s200,
              runSpacing: Space.s200,
              children: buttons,
            ),
          ),
      ],
    );
  }
}

/// Asks before disconnecting `connection` on `home`: what it takes away,
/// and from which other homes.
Future<void> confirmDisconnect(
  BuildContext context,
  String home,
  ConnectionView connection,
  ValueChanged<Intent> dispatch,
) async {
  final lines = disconnectLines(
    connection.address,
    connection.provider,
    connection.alsoOn,
  );
  if (await _confirm(context, "Disconnect ${connection.address}?", lines)) {
    dispatch(DisconnectIntent(home: home, connection: connection.id));
  }
}

/// Asks before disconnecting `connector` on `home`: what it takes away.
Future<void> confirmRemove(
  BuildContext context,
  String home,
  ConnectorView connector,
  ValueChanged<Intent> dispatch,
) async {
  final title = "Disconnect ${connector.name}?";
  final lines = [removeLine(connector)];
  if (await _confirm(context, title, lines, host: connector.host)) {
    dispatch(RemoveConnectorIntent(home: home, connector: connector.id));
  }
}

/// Whether the user disconnects, once `title` and `lines` say what it takes
/// away. `host` is the server that `lines` name, if they name one.
Future<bool> _confirm(
  BuildContext context,
  String title,
  List<String> lines, {
  String? host,
}) async {
  final p = LxPalette.of(context);
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => AppAlertDialog(
      title: Text(title),
      content: SizedBox(
        width: 380,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final line in lines)
              Padding(
                padding: const EdgeInsets.only(bottom: Space.s200),
                child: AddressText(
                  line,
                  host: host,
                  style: Fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    height: 1.4,
                  ),
                ),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: const Text("Cancel"),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          style: FilledButton.styleFrom(
            backgroundColor: p.error,
            foregroundColor: LxColors.grey1000,
            minimumSize: const Size(96, 44),
          ),
          child: const Text("Disconnect"),
        ),
      ],
    ),
  );
  return confirmed ?? false;
}
