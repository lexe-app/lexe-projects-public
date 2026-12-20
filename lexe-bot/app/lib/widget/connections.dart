// What a home's connections to the user's mail, calendar and files show:
// the steps and the flow that connect one, as an offer's card and Settings
// both show them, and each home's connections in Settings.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        BrokenConnectionState,
        CompletingConnectState,
        ConnectFlowView,
        ConnectIntent,
        ConnectableProvider,
        ConnectedConnectionState,
        ConnectionProvider,
        ConnectionView,
        DisconnectIntent,
        DisconnectedConnectionState,
        DismissConnectionIntent,
        FailedConnectState,
        Grant,
        HomeView,
        Intent,
        OpenConnectState,
        RejectedConnectState,
        StartingConnectState,
        UnknownConnectionState;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/connections.dart'
    show
        ConnectStep,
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
        sentence,
        startsAgain,
        stepTitle;
import 'package:lexe_bot/style.dart'
    show Fonts, LxColors, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show ErrorLine, PartTitle, Spinner, smallButton;
import 'package:lexe_bot/widget/markdown.dart' show openLink;

/// A home's flow: busy while it starts, the way back to its sign-in while
/// it is open, or how it ended. Nothing once it connected.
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
    final line = flowLine(flow.provider, flow.state);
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
    return Semantics(
      liveRegion: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          said,
          if (flow.state case OpenConnectState(:final link))
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: Wrap(
                spacing: Space.s200,
                runSpacing: Space.s200,
                children: [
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

/// Connecting an account in two steps, under one heading and in one box,
/// which stay in place as the step changes and only their words do. First a
/// row per provider in `providers`, with what it can connect and Connect;
/// then `step`, in the list's place: a row per grant, which the user ticks
/// where there is a choice, what every connection gives and who gets it, and
/// "Agree and continue", which sends the `connect` whose sign-in the app then
/// opens. Connect, Cancel and "Agree and continue" each `show` a step, or
/// none.
class ConnectSteps extends StatelessWidget {
  const ConnectSteps({
    super.key,
    required this.home,
    this.providers = const [],
    required this.step,
    this.asked = _firstAsked,
    this.tick,
    required this.show,
    required this.dispatch,
    this.reveal = false,
  });

  final String home;
  final List<ConnectableProvider> providers;
  final ConnectStep? step;

  /// What a provider's step ticks.
  final List<Grant> Function(ConnectStep step) asked;
  final void Function(ConnectStep step, Grant grant, bool on)? tick;
  final ValueChanged<ConnectStep?> show;
  final ValueChanged<Intent> dispatch;

  /// Whether a step scrolls its buttons into view as it opens, as in a chat,
  /// where it may open below what shows, or under a phone's keyboard. Else it
  /// stays where the list was.
  final bool reveal;

  static List<Grant> _firstAsked(ConnectStep step) => firstAsked(step.grants);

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
        if (step == null)
          _Box(
            rows: [
              for (final provider in this.providers)
                _ProviderRow(
                  provider: provider,
                  connect: () => this.show((
                    provider: provider.provider,
                    grants: provider.grants,
                    again: null,
                  )),
                ),
            ],
          )
        else
          _Step(
            step: step,
            asking: chooses(step) ? this.asked(step) : step.grants,
            tick: this.tick,
            reveal: this.reveal,
            agree: (grants) {
              this.dispatch(
                ConnectIntent(
                  home: this.home,
                  provider: step.provider,
                  grants: grants,
                ),
              );
              this.show(null);
            },
            cancel: () => this.show(null),
          ),
      ],
    );
  }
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

/// A provider, what it can connect, and Connect.
class _ProviderRow extends StatelessWidget {
  const _ProviderRow({required this.provider, required this.connect});

  final ConnectableProvider provider;
  final VoidCallback connect;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final name = providerName(this.provider.provider);
    return Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(name, style: _nameStyle(p)),
              Text(
                grantsLine(this.provider.provider, this.provider.grants),
                style: _lineStyle(p),
              ),
            ],
          ),
        ),
        const SizedBox(width: Space.s300),
        OutlinedButton(
          onPressed: this.connect,
          style: smallButton,
          child: Text("Connect", semanticsLabel: "Connect a $name account"),
        ),
      ],
    );
  }
}

/// A step, in the list's place: its box of grants, `asking` ticked, then
/// what every connection gives and who gets it, and its buttons.
class _Step extends StatefulWidget {
  const _Step({
    required this.step,
    required this.asking,
    required this.tick,
    required this.reveal,
    required this.agree,
    required this.cancel,
  });

  final ConnectStep step;
  final List<Grant> asking;
  final void Function(ConnectStep step, Grant grant, bool on)? tick;
  final bool reveal;
  final ValueChanged<List<Grant>> agree;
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
    final step = this.widget.step;
    final asking = this.widget.asking;
    final tick = chooses(step) ? this.widget.tick : null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Box(
          rows: [
            if (grantsPrompt(step) case final prompt?)
              Text(prompt, style: _lineStyle(p)),
            for (final grant in step.grants)
              _GrantRow(
                provider: step.provider,
                grant: grant,
                ticked: tick == null ? null : asking.contains(grant),
                tick: tick == null ? null : (on) => tick(step, grant, on),
              ),
          ],
        ),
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
        Padding(
          key: this.buttons,
          padding: const EdgeInsets.only(top: Space.s200),
          child: Wrap(
            spacing: Space.s200,
            runSpacing: Space.s200,
            children: [
              FilledButton(
                onPressed: asking.isEmpty
                    ? null
                    : () => this.widget.agree(asking),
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
/// name, and what the agent can do with it. The whole row ticks.
class _GrantRow extends StatelessWidget {
  const _GrantRow({
    required this.provider,
    required this.grant,
    required this.ticked,
    required this.tick,
  });

  final ConnectionProvider provider;
  final Grant grant;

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
        Padding(
          padding: EdgeInsets.only(
            left:
                (ticked != null ? tickSize + Space.s200 : 0) +
                iconSize +
                Space.s200,
          ),
          child: Text(offerLine(this.grant), style: _lineStyle(p)),
        ),
      ],
    );
    if (ticked == null || tick == null) return row;
    return MergeSemantics(
      child: InkWell(onTap: () => tick(!ticked), child: row),
    );
  }
}

/// A provider's or a grant's name in the steps' box.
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

/// A home's connections, under it in Settings: each with what its state
/// lets the user do, the home's flow, and the steps that connect a new
/// account at each provider the home connects at. With nothing to show, a
/// line says so. Connect again opens the step before its sign-in in the new
/// account's place.
class HomeConnections extends StatefulWidget {
  const HomeConnections({
    super.key,
    required this.home,
    required this.dispatch,
  });

  final HomeView home;
  final ValueChanged<Intent> dispatch;

  @override
  State<HomeConnections> createState() => _HomeConnectionsState();
}

class _HomeConnectionsState extends State<HomeConnections> {
  /// What the user ticked at each provider, once they tick there.
  final Map<ConnectionProvider, List<Grant>> ticked = {};

  /// The step before a sign-in, while it shows.
  ConnectStep? step;

  void show(ConnectStep? step) => this.setState(() => this.step = step);

  /// What a provider's step ticks.
  List<Grant> asked(ConnectStep step) =>
      this.ticked[step.provider] ?? firstAsked(step.grants);

  void tick(ConnectStep step, Grant grant, bool on) {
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
    final starts = startsAgain(flow);
    final nothing =
        home.connections.isEmpty &&
        providers != null &&
        providers.isEmpty &&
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
                    ? () => this.show((
                        provider: connection.provider,
                        grants: connection.grants,
                        again: connection.address,
                      ))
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
          if (starts && providers != null && providers.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: ConnectSteps(
                home: home.id,
                providers: providers,
                step: this.step,
                asked: this.asked,
                tick: this.tick,
                show: this.show,
                dispatch: this.widget.dispatch,
              ),
            ),
          if (nothing)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Text(nothingToConnect(home.name), style: secondary),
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

/// Asks before disconnecting `connection` on `home`: what it takes away,
/// and from which other homes.
Future<void> confirmDisconnect(
  BuildContext context,
  String home,
  ConnectionView connection,
  ValueChanged<Intent> dispatch,
) async {
  final p = LxPalette.of(context);
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text("Disconnect ${connection.address}?"),
      content: SizedBox(
        width: 380,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final line in disconnectLines(
              connection.address,
              connection.provider,
              connection.alsoOn,
            ))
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
  if (confirmed ?? false) {
    dispatch(DisconnectIntent(home: home, connection: connection.id));
  }
}
