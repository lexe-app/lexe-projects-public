// What a home's connections to the user's mail, calendar and files show:
// the flow that connects one, as an offer's card and Settings both show it,
// and each home's connections in Settings.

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
        continueWith,
        disclosure,
        disconnectLines,
        disconnectedHere,
        firstAsked,
        flowLine,
        grantLabel,
        grantsWords,
        nothingToConnect,
        privacyPolicy,
        providerName,
        providersOf,
        sentence,
        startsAgain;
import 'package:lexe_bot/style.dart' show Fonts, LxColors, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show ErrorLine, Spinner, smallButton;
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

/// The step before `provider`'s sign-in, in place of the button that asked
/// for it: what connecting `grants` to `home` gives, and who gets it. Only
/// "Agree and continue" sends the `connect` whose sign-in the app then
/// opens. It and Cancel both `close` the step.
class ConnectDisclosure extends StatefulWidget {
  const ConnectDisclosure({
    super.key,
    required this.home,
    required this.provider,
    required this.grants,
    required this.dispatch,
    required this.close,
  });

  final String home;
  final ConnectionProvider provider;
  final List<Grant> grants;
  final ValueChanged<Intent> dispatch;
  final VoidCallback close;

  @override
  State<ConnectDisclosure> createState() => _ConnectDisclosureState();
}

class _ConnectDisclosureState extends State<ConnectDisclosure> {
  final GlobalKey buttons = GlobalKey();

  @override
  void initState() {
    super.initState();
    // In a chat scrolled up, or under a phone's keyboard, the step may open
    // below what shows, so it scrolls its buttons into view.
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => this.buttons.currentContext?.findRenderObject()?.showOnScreen(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final step = this.widget;
    final (:title, :lines) = disclosure(step.provider, step.grants);
    final style = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Semantics(
          header: true,
          child: Text(
            title,
            style: style.copyWith(
              color: p.foreground,
              fontVariations: [Fonts.weightMedium],
            ),
          ),
        ),
        for (final line in lines)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: Text(line, style: style),
          ),
        TextButton(
          onPressed: () => unawaited(openLink(privacyPolicy)),
          style: TextButton.styleFrom(
            foregroundColor: p.link,
            padding: EdgeInsets.zero,
            minimumSize: const Size(0, 36),
          ),
          child: const Text("Privacy policy"),
        ),
        Padding(
          key: this.buttons,
          padding: const EdgeInsets.only(top: Space.s200),
          child: Wrap(
            spacing: Space.s200,
            runSpacing: Space.s200,
            children: [
              FilledButton(
                onPressed: () {
                  step.dispatch(
                    ConnectIntent(
                      home: step.home,
                      provider: step.provider,
                      grants: step.grants,
                    ),
                  );
                  step.close();
                },
                style: smallButton,
                child: const Text("Agree and continue"),
              ),
              TextButton(
                onPressed: step.close,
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

/// A home's connections, under it in Settings: each with what its state
/// lets the user do, the home's flow, and a form that connects more at each
/// provider the home connects at. With nothing to show, a line says so. A
/// flow starts from the step before its sign-in, in the form's place.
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
  /// What the user ticked at each provider, once they tick a chip there.
  final Map<ConnectionProvider, List<Grant>> ticked = {};

  /// What the step before a sign-in asks for, while it shows.
  ({ConnectionProvider provider, List<Grant> grants})? asking;

  void ask(ConnectionProvider provider, List<Grant> grants) =>
      this.setState(() => this.asking = (provider: provider, grants: grants));

  /// What a provider's button asks for.
  List<Grant> asked(ConnectableProvider p) =>
      this.ticked[p.provider] ?? firstAsked(p.grants);

  void tick(ConnectableProvider p, Grant grant, bool on) {
    final was = this.asked(p);
    this.ticked[p.provider] = [
      for (final g in p.grants)
        if (g == grant ? on : was.contains(g)) g,
    ];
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
          Text(
            "Connections",
            style: Fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size100,
              fontVariations: [Fonts.weightSemiBold],
            ),
          ),
          for (final connection in home.connections)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: _Connection(
                home: home.id,
                connection: connection,
                connectAgain: starts && connectsAt(connection.provider)
                    ? () => this.ask(connection.provider, connection.grants)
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
          if (this.asking case (:final provider, :final grants) when starts)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: ConnectDisclosure(
                home: home.id,
                provider: provider,
                grants: grants,
                dispatch: this.widget.dispatch,
                close: () => this.setState(() => this.asking = null),
              ),
            )
          else if (starts && providers != null && providers.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: this.form(providers),
            ),
          if (nothing)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Text(nothingToConnect, style: secondary),
            ),
        ],
      ),
    );
  }

  /// A row per provider: its button, and a chip per grant where it grants
  /// more than one.
  Widget form(List<ConnectableProvider> providers) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text("Connect", style: Fonts.fontUI.copyWith(fontSize: Fonts.size200)),
        for (final p in providers)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: Wrap(
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: Space.s200,
              runSpacing: Space.s100,
              children: [
                OutlinedButton(
                  onPressed: this.asked(p).isEmpty
                      ? null
                      : () => this.ask(p.provider, this.asked(p)),
                  style: smallButton,
                  child: Text(continueWith(p.provider)),
                ),
                if (p.grants.length > 1)
                  for (final grant in p.grants)
                    FilterChip(
                      label: Text(grantLabel(p.provider, grant)),
                      selected: this.asked(p).contains(grant),
                      onSelected: (on) =>
                          this.setState(() => this.tick(p, grant, on)),
                    ),
              ],
            ),
          ),
      ],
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

  /// Shows the step before a sign-in that connects it again: a broken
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
              child: Text("Remove it at ${providerName(provider)}"),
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
