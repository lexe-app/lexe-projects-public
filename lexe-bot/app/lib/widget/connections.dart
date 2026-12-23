// What a home's connections to the user's mail, calendar and files and its
// connectors to services show: the steps and the flow that connect one, as
// an offer's card and Settings both show them, and each home's connections
// and connectors in Settings.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddressConnectTarget,
        AskAgainIntent,
        BrokenConnectionState,
        CompletingConnectState,
        ConnectConnectorIntent,
        ConnectFlowView,
        ConnectIntent,
        ConnectTarget,
        ConnectableProvider,
        ConnectedConnectionState,
        ConnectionProvider,
        ConnectionView,
        ConnectorView,
        DisconnectIntent,
        DisconnectedConnectionState,
        DismissConnectionIntent,
        DrawnOpening,
        ErrorView,
        FailedConnectState,
        Grant,
        HomeView,
        Intent,
        ListedConnectorView,
        OpenConnectState,
        RejectedConnectState,
        RemoveConnectorIntent,
        RemovedConnectorStateView,
        SettingsView,
        SignInConnectorStateView,
        StartingConnectState,
        UnknownConnectionState;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/connections.dart'
    show
        AddressStep,
        ConnectStep,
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
import 'package:lexe_bot/style.dart'
    show Fonts, LxColors, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show ErrorLine, PartTitle, Spinner, smallButton;
import 'package:lexe_bot/widget/markdown.dart' show openLink;

/// A home's flow: busy while it starts, the way back to its sign-in while
/// it is open, each with Cancel, or how it ended. Nothing once it connected.
class ConnectFlowStatus extends StatelessWidget {
  const ConnectFlowStatus({
    super.key,
    required this.home,
    required this.flow,
    required this.dispatch,
  });

  final String home;
  final ConnectFlowView flow;
  final ValueChanged<Intent> dispatch;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final flow = this.flow;
    final line = flowLine(flow);
    if (line == null) return const SizedBox.shrink();

    final style = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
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
    final link = switch (flow.state) {
      OpenConnectState(:final link) => link,
      _ => null,
    };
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
                  if (link != null)
                    FilledButton(
                      onPressed: () => unawaited(openLink(link)),
                      style: smallButton,
                      child: const Text("Open the sign-in"),
                    ),
                  TextButton(
                    onPressed: () =>
                        this.dispatch(DismissConnectionIntent(home: this.home)),
                    style: smallButton,
                    child: const Text("Cancel"),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

/// Connecting an account or a service in two steps, under one heading and
/// in one box, which stay in place as the step changes and only their words
/// do. First a row per provider in `providers` and per service in
/// `services`, with what it connects and Connect, then with `services` a
/// row that adds a server by its address; then `step`, in the list's place:
/// a provider's grants, which the user ticks where there is a choice, or
/// what the agent reaches through a service, with a pasted API token where
/// its server takes one, or a server's address. Then what every connection
/// gives and who gets it, and "Agree and continue", which sends the intent
/// that starts the home's flow, whose sign-in the app then opens. Connect,
/// Cancel and "Agree and continue" each `show` a step, or none. A step the
/// client refuses by `connect` opens again, saying why, with what was typed.
class ConnectSteps extends StatelessWidget {
  const ConnectSteps({
    super.key,
    required this.home,
    this.view,
    required this.settings,
    this.providers = const [],
    this.services,
    required this.step,
    this.asked = _firstAsked,
    this.tick,
    required this.show,
    required this.dispatch,
    this.connect,
    this.firstChat,
    this.reveal = false,
  });

  final String home;

  /// The home as the client shows it, which says where a service's token is
  /// made, if it knows the home.
  final HomeView? view;

  /// The account's settings, which say what a provider's mail allows, once
  /// they come.
  final SettingsView? settings;
  final List<ConnectableProvider> providers;

  /// The services to list, null where the home connects none.
  final List<ListedConnectorView>? services;
  final ConnectStep? step;

  /// What a provider's step ticks.
  final List<Grant> Function(ProviderStep step) asked;
  final void Function(ProviderStep step, Grant grant, bool on)? tick;
  final ValueChanged<ConnectStep?> show;
  final ValueChanged<Intent> dispatch;

  /// Sends an intent that starts the home's flow, with where its refusal
  /// goes, else `dispatch` does, and a refusal shows as any error does.
  final Connect? connect;

  /// Only the opening's connect line supplies this. Read the pick at
  /// approval, but keep it in the composer until a chat actually opens.
  final ({DrawnOpening opening, ValueGetter<String?> model})? firstChat;

  /// Whether a step scrolls its buttons into view as it opens, as in a chat,
  /// where it may open below what shows, or under a phone's keyboard. Else it
  /// stays where the list was.
  final bool reveal;

  static List<Grant> _firstAsked(ProviderStep step) => firstAsked(step.grants);

  /// Sends `intent`, which starts the home's flow, and closes the step; a
  /// refusal shows the step that `refused` gives, saying why.
  void start(Intent intent, ConnectStep Function(String why) refused) {
    this.show(null);
    final connect = this.connect;
    if (connect == null) return this.dispatch(intent);
    connect(intent, (error) => this.show(refused(sentence(error.message))));
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final step = this.step;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Semantics(
          header: true,
          child: Text(
            step == null ? newAccount : stepTitle(step),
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
          : () => this.start(
              ConnectIntent(
                home: this.home,
                provider: step.provider,
                grants: asking,
                opening: this.firstChat?.opening,
                firstChatModel: this.firstChat?.model(),
              ),
              (why) => ProviderStep(
                provider: step.provider,
                grants: step.grants,
                again: step.again,
                refused: why,
              ),
            ),
      cancel: () => this.show(null),
    );
  }

  /// A service's step, or a server's by its address.
  Widget serviceStep(ConnectStep step) => _ServiceForm(
    // A step opened in another's place, as by Sign in again, starts anew.
    key: ObjectKey(step),
    home: this.home,
    step: step,
    tokenAt: tokenAt(step, this.view),
    reveal: this.reveal,
    start: this.start,
    cancel: () => this.show(null),
  );
}

/// Sends `intent`, which starts a home's flow, and gives `refused` the
/// client's refusal of it in place of the app's notice.
typedef Connect = void Function(Intent intent, ValueChanged<ErrorView> refused);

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
    return Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(this.name, style: _nameStyle(p)),
              Text(this.line, style: _lineStyle(p)),
            ],
          ),
        ),
        const SizedBox(width: Space.s300),
        OutlinedButton(
          onPressed: this.press,
          style: smallButton,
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
    required this.box,
    required this.reveal,
    required this.refused,
    required this.agree,
    required this.cancel,
  });

  final Widget box;
  final bool reveal;
  final String? refused;
  final VoidCallback? agree;
  final VoidCallback cancel;

  @override
  State<_Step> createState() => _StepState();
}

class _StepState extends State<_Step> {
  final GlobalKey buttons = GlobalKey();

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
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        this.widget.box,
        for (final line in disclosed)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text("•", style: _lineStyle(p)),
                const SizedBox(width: Space.s200),
                Expanded(
                  child: Text.rich(
                    TextSpan(
                      children: [
                        TextSpan(text: line.before),
                        TextSpan(text: line.bold, style: _boldStyle(p)),
                        TextSpan(text: line.after),
                      ],
                    ),
                    style: _lineStyle(p),
                  ),
                ),
              ],
            ),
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
                onPressed: this.widget.agree,
                style: smallButton,
                child: const Text("Agree and continue"),
              ),
              TextButton(
                onPressed: this.widget.cancel,
                style: smallButton,
                child: const Text("Cancel"),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

/// A grant in a step's box: its tick where the user chooses, its icon and
/// name, and what the agent may do with it, once known. The whole row ticks.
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
    final row = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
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
            Expanded(
              child: Text(
                grantLabel(this.provider, this.grant),
                style: _nameStyle(p),
              ),
            ),
          ],
        ),
        // Under the name.
        if (line != null)
          Padding(
            padding: EdgeInsets.only(
              left:
                  (ticked != null ? tickSize + Space.s200 : 0) +
                  iconSize +
                  Space.s200,
            ),
            child: Text(line, style: _lineStyle(p)),
          ),
      ],
    );
    if (ticked == null || tick == null) return row;
    return MergeSemantics(
      child: InkWell(onTap: () => tick(!ticked), child: row),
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
    required this.tokenAt,
    required this.reveal,
    required this.start,
    required this.cancel,
  });

  final String home;

  /// A [ServiceStep] or an [AddressStep].
  final ConnectStep step;

  /// Where the user makes a token that its server takes, `""` where nobody
  /// says, or null where the step takes none.
  final String? tokenAt;
  final bool reveal;
  final void Function(Intent intent, ConnectStep Function(String) refused)
  start;
  final VoidCallback cancel;

  @override
  State<_ServiceForm> createState() => _ServiceFormState();
}

class _ServiceFormState extends State<_ServiceForm> {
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
  late final Listenable fields = Listenable.merge([this.url, this.token]);

  /// Whether the user chose to paste a token in place of a sign-in.
  late bool byToken = this.typed.token != null;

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
    final ConnectTarget? target = switch (this.widget.step) {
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

  /// Starts its flow, if the step has what it needs; a refusal opens the
  /// step again with what is typed now.
  void agree() {
    final (intent, step) = (this.intent, this.widget.step);
    if (intent == null) return;
    // The step closes as it is sent, so a refusal opens a new one.
    final Typed typed = (
      url: this.url.text,
      name: this.name.text,
      token: this.byToken ? this.token.text : null,
    );
    this.widget.start(
      intent,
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
    final box = _Box(
      rows: [
        if (this.widget.step case ServiceStep(:final about))
          _ServiceRow(about: about)
        else
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              TextField(
                controller: this.url,
                keyboardType: TextInputType.url,
                textInputAction: TextInputAction.go,
                onSubmitted: (_) => this.agree(),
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
                onSubmitted: (_) => this.agree(),
                decoration: const InputDecoration(
                  labelText: "Name",
                  hintText: "Optional",
                  helperText: "Leave empty to name it after its address.",
                  helperMaxLines: 2,
                ),
              ),
              const SizedBox(height: Space.s300),
              Text(serviceDoes(null), style: _lineStyle(p)),
            ],
          ),
        if (tokenAt != null) this.tokenRow(tokenAt),
      ],
    );
    return ListenableBuilder(
      listenable: this.fields,
      builder: (context, _) => _Step(
        box: box,
        reveal: this.widget.reveal,
        refused: this.widget.step.refused,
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
          style: smallButton,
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
          onSubmitted: (_) => this.agree(),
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
            style: smallButton,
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
  const _ServiceRow({required this.about});

  final ServiceAbout about;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(this.about.name, style: _nameStyle(p)),
        if (serverLine(this.about) case final server?)
          Text(server, style: _lineStyle(p)),
        Padding(
          padding: const EdgeInsets.only(top: Space.s100),
          child: Text(serviceDoes(this.about), style: _lineStyle(p)),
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
    required this.dispatch,
    this.connect,
  });

  final HomeView home;

  /// As [ConnectSteps.settings].
  final SettingsView? settings;
  final ValueChanged<Intent> dispatch;

  /// As [ConnectSteps.connect].
  final Connect? connect;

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
      this.widget.dispatch(DismissConnectionIntent(home: home.id));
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
    bool connectsAt(ConnectionProvider provider) =>
        providers?.any((p) => p.provider == provider) ?? false;
    final listed = services(home);
    final starts = startsAgain(flow);
    final nothing =
        home.connections.isEmpty &&
        providers != null &&
        providers.isEmpty &&
        listed == null &&
        why == null;

    return Padding(
      padding: const EdgeInsets.fromLTRB(48, 0, Space.s200, Space.s300),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const PartTitle("Connections"),
          for (final connection in home.connections)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: _Connection(
                home: home.id,
                connection: connection,
                connectAgain: starts && connectsAt(connection.provider)
                    ? () => this.show(
                        ProviderStep(
                          provider: connection.provider,
                          grants: connection.grants,
                          again: connection.address,
                        ),
                      )
                    : null,
                dispatch: this.widget.dispatch,
              ),
            ),
          for (final connector in home.connectors)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: _Connector(
                home: home.id,
                connector: connector,
                signInAgain: canConnectService(home)
                    ? () => this.show(againStep(connector))
                    : null,
                dispatch: this.widget.dispatch,
              ),
            ),
          if (flow != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: ConnectFlowStatus(
                home: home.id,
                flow: flow,
                dispatch: this.widget.dispatch,
              ),
            ),
          if (starts && why != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Text(why, style: secondary),
            ),
          if (starts && ((providers?.isNotEmpty ?? false) || listed != null))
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
                dispatch: this.widget.dispatch,
                connect: this.widget.connect,
              ),
            ),
          if (nothing)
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
    required this.dispatch,
  });

  final String home;
  final ConnectionView connection;

  /// Opens the step before a sign-in that connects it again: a broken
  /// connection's "Connect again", while the home can start a flow at its
  /// provider.
  final VoidCallback? connectAgain;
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
      style: smallButton,
      child: const Text("Disconnect"),
    );
    final (Widget? said, List<Widget> buttons) = switch (connection.state) {
      ConnectedConnectionState() => (null, [disconnect]),
      BrokenConnectionState(:final why) => (
        ErrorLine(sentence(why)),
        [
          if (this.connectAgain case final connectAgain?)
            OutlinedButton(
              onPressed: connectAgain,
              style: smallButton,
              child: const Text("Connect again"),
            ),
          disconnect,
        ],
      ),
      DisconnectedConnectionState(revoked: true) => (
        Text("Disconnected", style: secondary),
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
        Text(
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
    required this.signInAgain,
    required this.dispatch,
  });

  final String home;
  final ConnectorView connector;

  /// Opens the step that signs in to it again: "Sign in again", while it
  /// needs a sign-in and the home can start a flow.
  final VoidCallback? signInAgain;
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
    final line = connectorLine(connector);
    final signIn = connector.state is SignInConnectorStateView;
    final kept = connector.state is! RemovedConnectorStateView;
    final name = connector.name;
    final disconnect = connector.removing ? "Disconnecting" : "Disconnect";
    final buttons = [
      if (signIn && this.signInAgain != null)
        OutlinedButton(
          onPressed: this.signInAgain,
          style: smallButton,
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
          style: smallButton,
          child: Text(
            connector.removing ? "$disconnect…" : disconnect,
            semanticsLabel: "$disconnect $name",
          ),
        ),
    ];

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          connector.name,
          style: Fonts.fontUI.copyWith(
            fontSize: Fonts.size200,
            fontVariations: [Fonts.weightMedium],
          ),
        ),
        Text(connectorSummary(connector), style: secondary),
        if (line != null)
          Padding(
            padding: const EdgeInsets.only(top: Space.s100),
            child: signIn ? ErrorLine(line) : Text(line, style: secondary),
          ),
        if (kept && connector.tools.isNotEmpty)
          ExpansionTile(
            title: Text("Its tools", style: secondary),
            dense: true,
            tilePadding: EdgeInsets.zero,
            childrenPadding: const EdgeInsets.only(bottom: Space.s200),
            expandedCrossAxisAlignment: CrossAxisAlignment.start,
            shape: const Border(),
            collapsedShape: const Border(),
            children: [
              for (final tool in connector.tools)
                Wrap(
                  spacing: Space.s200,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    Text(tool.title ?? tool.name, style: secondary),
                    if (tool.alwaysAsks)
                      Text(
                        "Always asks first",
                        style: secondary.copyWith(color: p.fgTertiary),
                      )
                    else if (tool.alwaysAllowed) ...[
                      Text(
                        "Always allowed",
                        style: secondary.copyWith(color: p.fgTertiary),
                      ),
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
                      Text(
                        "Asks first",
                        style: secondary.copyWith(color: p.fgTertiary),
                      ),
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
  if (await _confirm(context, title, [removeLine(connector)])) {
    dispatch(RemoveConnectorIntent(home: home, connector: connector.id));
  }
}

/// Whether the user disconnects, once `title` and `lines` say what it takes
/// away.
Future<bool> _confirm(
  BuildContext context,
  String title,
  List<String> lines,
) async {
  final p = LxPalette.of(context);
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => AlertDialog(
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
                child: Text(
                  line,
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
