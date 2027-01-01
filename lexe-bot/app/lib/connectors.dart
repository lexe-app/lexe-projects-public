// The words and decisions of connectors, services' own tools connected to a
// home: what Settings says of each, and the step before connecting one,
// from Settings or the agent's offer.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddressConnectTarget,
        AgainConnectTarget,
        AnotherConnectTarget,
        ApprovalMode,
        ConnectTarget,
        ConnectedConnectorStateView,
        ConnectorOfferBlockContent,
        ConnectorView,
        HomeKind,
        HomeView,
        ListedConnectTarget,
        ListedConnectorView,
        ReadyConnectableView,
        RemovedConnectorStateView,
        SendMode,
        SettingsView,
        SignInConnectorStateView,
        UnknownConnectorStateView;
import 'package:lexe_bot/connections.dart'
    show
        AddressStep,
        ConnectStep,
        ServiceAbout,
        ServiceStep,
        sentence,
        startsAgain;

/// The step before connecting the listed `service`.
ServiceStep listedStep(ListedConnectorView service) => ServiceStep(
  target: ListedConnectTarget(key: service.key),
  about: (
    name: service.name,
    host: service.host,
    runBy: service.runBy,
    what: service.what,
  ),
  tokens: true,
);

/// The step before signing in to `connector` again.
ServiceStep againStep(ConnectorView connector) {
  final service = connector.service;
  return ServiceStep(
    target: AgainConnectTarget(connector: connector.id),
    about: (
      name: connector.name,
      host: connector.host,
      runBy: service?.runBy,
      what: service?.what,
    ),
    tokens: true,
  );
}

/// The step that asks how to name another account at this service.
ServiceStep anotherStep(ConnectorView connector) => ServiceStep(
  target: AnotherConnectTarget(connector: connector.id, name: ""),
  about: againStep(connector).about,
  tokens: true,
);

/// The step before connecting what `offer` names, by its sign-in alone.
ServiceStep offerStep(ConnectorOfferBlockContent offer) => ServiceStep(
  target: offer.target,
  about: (
    name: offer.name,
    host: offer.host,
    runBy: offer.runBy,
    what: offer.what,
  ),
  tokens: false,
);

ConnectorView? _targetConnector(ConnectTarget target, HomeView? home) =>
    switch (target) {
      AgainConnectTarget(:final connector) ||
      AnotherConnectTarget(
        :final connector,
      ) => home?.connectors.where((c) => c.id == connector).firstOrNull,
      _ => null,
    };

/// Where the user makes an API token that `step`'s server takes in place
/// of a sign-in, as `home` says now: `""` for a server that may take one,
/// which nobody says, and null where the step takes none. A connector the
/// user added by its address may take one, whatever its server is.
String? tokenAt(ConnectStep step, HomeView? home) {
  if (step is AddressStep) return "";
  if (step is! ServiceStep || !step.tokens) return null;
  switch (step.target) {
    case ListedConnectTarget(:final key):
      final listed = home?.connect.listed ?? const [];
      return listed.where((s) => s.key == key).firstOrNull?.tokenAt;
    case AgainConnectTarget() || AnotherConnectTarget():
      final kept = _targetConnector(step.target, home);
      if (kept == null) return null;
      return kept.listed != null ? kept.service?.tokenAt : "";
    case _:
      return null;
  }
}

/// What a listed service reaches, as its row says: "Mail, calendar and…".
String reachLine(ListedConnectorView service) {
  final what = service.what;
  return what.isEmpty ? what : "${what[0].toUpperCase()}${what.substring(1)}";
}

/// Where a service's server is, and who runs it.
String? serverLine(ServiceAbout about) => switch ((about.host, about.runBy)) {
  (final host?, final runBy?) => "$host, run by $runBy",
  (final host?, null) => host,
  (null, final runBy?) => "Run by $runBy",
  (null, null) => null,
};

/// What the step says the agent can do and when it asks.
/// Twin of `serviceDoes` in the web's `connectors.ts`.
String serviceDoes(ServiceStep? step, HomeView? home, SettingsView? settings) {
  final connector = step == null ? null : _targetConnector(step.target, home);
  if (step == null ||
      step.target is AddressConnectTarget ||
      (connector != null && connector.listed == null)) {
    return "The agent can use the server's own tools. It asks before each use "
        "unless you've chosen Always allow for that tool.";
  }

  final about = step.about;
  final name = step.target is ListedConnectTarget
      ? about.name
      : connector?.service?.name;
  final tools = name == null ? "the service's own tools" : "$name's own tools";
  final what = about.what;
  final reach = what == null
      ? "The agent can use $tools."
      : "The agent can reach your $what through $tools.";
  if (settings == null) return reach;
  if (settings.mode == ApprovalMode.ask) {
    return "$reach It asks before a tool that changes anything.";
  }
  if (settings.send.mode == SendMode.ask) {
    return "$reach It asks before using tools that may send to other people. "
        "Your Settings let it go ahead without asking for other changes. "
        "Some tools still ask every time.";
  }
  return "$reach Your Settings let it go ahead without asking, including when "
      "it sends to other people. Some tools still ask every time.";
}

/// The number of tools offered by a service.
String toolCount(int count) => count == 1 ? "1 tool" : "$count tools";

/// A connector's line under its name: "mcp.hey.com · 12 tools".
String connectorSummary(ConnectorView connector) {
  final count = connector.tools.length;
  return count == 0
      ? connector.host
      : "${connector.host} · ${toolCount(count)}";
}

/// The line of `connector`'s state, none while it works.
String? connectorLine(ConnectorView connector) => switch (connector.state) {
  ConnectedConnectorStateView() => null,
  SignInConnectorStateView(:final why) => sentence(why),
  RemovedConnectorStateView(revoked: true) => "Disconnected",
  RemovedConnectorStateView() =>
    "lexe.bot no longer has access, but ${connector.name} may still list "
        "lexe.bot.",
  UnknownConnectorStateView() => "Update lexe.bot to see this connector.",
};

/// What disconnecting `connector` does, as Disconnect asks first.
String removeLine(ConnectorView connector) {
  final ConnectorView(:name, :host) = connector;
  return "lexe.bot loses access to $name at $host. Chats and routines "
      "can't use $name until you connect it again.";
}

/// The services that Settings offers to connect on `home`: those it lists
/// with no connector kept; null while it can't connect any, as when it is
/// too old to.
List<ListedConnectorView>? services(HomeView home) {
  final listed = home.connect.listed;
  if (home.connect.can is! ReadyConnectableView || listed == null) return null;
  final kept = {
    for (final connector in home.connectors)
      if (connector.state is! RemovedConnectorStateView) connector.listed,
  };
  return [
    for (final service in listed)
      if (!kept.contains(service.key)) service,
  ];
}

/// The line of a home on a person's own computer whose lexebot is too old
/// to list services, none of Cloud, which the person can't update.
String? updateLine(HomeView home) {
  final ready = home.connect.can is ReadyConnectableView;
  if (!ready || home.connect.listed != null) return null;
  if (home.kind != HomeKind.machine) return null;
  return "Update lexebot on ${home.name} to connect more services.";
}

/// Whether `home` may be asked now to connect a service: it runs no flow.
bool canConnectService(HomeView home) =>
    startsAgain(home.connect.flow) && services(home) != null;
