// The words and decisions of connections to the user's mail, calendar and
// files: the agent's offer to connect one in a chat, each home's
// connections in Settings, and the steps before connecting an account or a
// service.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AgainConnectTarget,
        AnotherConnectTarget,
        CompletingConnectState,
        ConnectFlowView,
        ConnectTarget,
        ConnectableProvider,
        ConnectedConnectState,
        ConnectionProvider,
        ExpiredConnectState,
        FailedConnectState,
        Grant,
        HomeView,
        OpenConnectState,
        ReadyConnectableView,
        RejectedConnectState,
        SettingsView,
        StartingConnectState,
        UnavailableConnectableView;

/// A provider's name, as its buttons and rows say it.
String providerName(ConnectionProvider provider) => switch (provider) {
  ConnectionProvider.google => "Google",
  ConnectionProvider.microsoft => "Microsoft",
  ConnectionProvider.dropbox => "Dropbox",
  ConnectionProvider.unknown => "Another provider",
};

/// What `grants` give: "Mail", "Mail and calendar", "Files"…
String grantsWords(List<Grant> grants) {
  final said = listed([
    for (final grant in Grant.values)
      if (grants.contains(grant)) grant.name,
  ]);
  if (said.isEmpty) return "Nothing";
  return "${said[0].toUpperCase()}${said.substring(1)}";
}

/// A grant's name at `provider`, which names its drive for files.
String grantLabel(ConnectionProvider provider, Grant grant) =>
    switch ((provider, grant)) {
      (ConnectionProvider.google, Grant.files) => "Drive",
      (ConnectionProvider.microsoft, Grant.files) => "OneDrive",
      _ => grantsWords([grant]),
    };

/// What `grants` at `provider` give, as the list of providers says it:
/// "Mail, calendar, Drive", "Files"…
String grantsLine(ConnectionProvider provider, List<Grant> grants) => [
  for (final (i, grant) in Grant.values.where(grants.contains).indexed)
    i > 0 && grant != Grant.files
        ? grantLabel(provider, grant).toLowerCase()
        : grantLabel(provider, grant),
].join(", ");

/// What a provider's step asks for until the user ticks there: its one
/// grant, else all but files, which the user ticks to let the agent in their
/// drive.
List<Grant> firstAsked(List<Grant> grants) => grants.length == 1
    ? grants
    : [
        for (final grant in grants)
          if (grant != Grant.files) grant,
      ];

/// The offer's title.
String offerTitle(Grant grant) => switch (grant) {
  Grant.mail => "Connect your mail",
  Grant.calendar => "Connect your calendar",
  Grant.files => "Connect your files",
};

/// What the agent may do with `grant` once it is connected. Of mail,
/// `settings` say it, as their send setting decides whether the agent asks
/// before it sends any; null until they come.
String? offerLine(Grant grant, SettingsView? settings) => switch (grant) {
  Grant.mail => settings?.send.mail,
  Grant.calendar =>
    "The agent can read and change the events in your calendar.",
  Grant.files =>
    "The agent can find and read your files, and add new files, but never "
        "changes or deletes a file.",
};

/// The offer's button that shows the step before a sign-in at `provider`.
String continueWith(ConnectionProvider provider) =>
    "Continue with ${providerName(provider)}";

/// lexe.bot's privacy policy, which the step before a sign-in links to, as
/// does the sign-up form.
const String privacyPolicy = "https://lexe.bot/privacy";

/// lexe.bot's terms, which the sign-up form links to.
const String terms = "https://lexe.bot/terms";

/// The step before connecting, in the place of the list that opened it,
/// then what every connection gives and who gets it.
sealed class ConnectStep {
  const ConnectStep({this.refused});

  /// Why the client refused the step once sent, which it says.
  final String? refused;
}

/// The step before a sign-in at `provider`, as Google asks before its
/// consent screen: a row per grant in `grants`, which the user ticks where
/// there is a choice. `again`, the address of the connection it connects
/// again, asks for its grants alone unless the user is changing them.
final class ProviderStep extends ConnectStep {
  const ProviderStep({
    required this.provider,
    required this.grants,
    this.again,
    this.changesGrants = false,
    super.refused,
  });

  final ConnectionProvider provider;
  final List<Grant> grants;
  final String? again;

  /// Lets the user edit the grants on an already connected account.
  final bool changesGrants;
}

/// The step before connecting `target`, as `about` says: what the agent
/// reaches through it, and a pasted API token where its server takes one,
/// if it `tokens`.
final class ServiceStep extends ConnectStep {
  const ServiceStep({
    required this.target,
    required this.about,
    required this.tokens,
    this.typed = untyped,
    super.refused,
  });

  final ConnectTarget target;
  final ServiceAbout about;
  final bool tokens;

  /// A Settings step still needs the name. An offer already has one.
  bool get asksAccountName => switch (this.target) {
    AnotherConnectTarget(name: "") => true,
    _ => false,
  };

  /// What the user typed in it before, as a refused step shows it again.
  final Typed typed;
}

/// The step before connecting a server by the address that it asks for.
final class AddressStep extends ConnectStep {
  const AddressStep({this.typed = untyped, super.refused});

  /// What the user typed in it before, as a refused step shows it again.
  final Typed typed;
}

/// What a service's step says of it, each of `host`, `runBy` and `what`
/// null where its home doesn't say.
typedef ServiceAbout = ({
  String name,
  String? host,
  String? runBy,
  String? what,
});

/// What the user typed in a service's step: a server's address and name,
/// and a pasted token, if they chose to paste one.
typedef Typed = ({String url, String name, String? token});

/// A step's fields before the user types in them.
const Typed untyped = (url: "", name: "", token: null);

/// Whether `step` lets the user choose among its grants.
bool chooses(ProviderStep step) =>
    step.changesGrants || (step.again == null && step.grants.length > 1);

/// The heading of the choices that connect a new account.
const String newAccount = "Connect a new account";

/// A step's heading, in the new account's heading's place.
String stepTitle(ConnectStep step) => switch (step) {
  ProviderStep(:final again?) => "Connect $again again",
  ProviderStep(:final provider) =>
    "Connect a ${providerName(provider)} account",
  ServiceStep(asksAccountName: true) => "Add another account",
  ServiceStep(:final about, :final target) => connectTitle(about.name, target),
  AddressStep() => "Add a service by its address",
};

/// What connects `name` as `target`: "Connect HEY", "Sign in to HEY again".
String connectTitle(String name, ConnectTarget target) => switch (target) {
  AgainConnectTarget() => "Sign in to $name again",
  _ => "Connect $name",
};

/// What a step's box says above its grants: nothing above a lone grant
/// that the user can't untick, whose row says it all.
String? grantsPrompt(ProviderStep step) {
  if (chooses(step)) return "What can your agent use?";
  return step.grants.length > 1 ? "What your agent can use" : null;
}

/// A line of what the step says of every connection, `bold` between
/// `before` and `after`.
typedef Disclosed = ({String before, String bold, String after});

/// What the step says of every connection. Only a cloud home connects, and
/// its model is Tinfoil's, behind its host's checker.
const List<Disclosed> disclosed = [
  (
    before: "",
    bold: "Only your agent can use this access.",
    after: " Lexe can't.",
  ),
  (
    before:
        "What the agent reads goes to the AI model, in a hardware enclave at "
        "Tinfoil. ",
    bold: "Neither Tinfoil nor Lexe can read it.",
    after: "",
  ),
  (
    before: "",
    bold: "Never used for ads or to train a model.",
    after: " Disconnect any time in Settings.",
  ),
];

/// The providers a flow on `home` may start at, each with what it grants,
/// null while the core doesn't know, and why there are none if the home
/// says why. A provider this version doesn't know is left out, as no intent
/// can name it.
(List<ConnectableProvider>?, String?) providersOf(HomeView? home) =>
    switch (home?.connect.can) {
      ReadyConnectableView(:final providers) => (
        [
          for (final p in providers)
            if (p.provider != ConnectionProvider.unknown) p,
        ],
        null,
      ),
      UnavailableConnectableView(:final why) => (const [], sentence(why)),
      null => (null, null),
    };

/// Whether Settings has anything to say of `home`'s connections and
/// connectors: not of one without any that never said what it can connect,
/// as before it is paired.
bool showsConnections(HomeView home) =>
    home.connections.isNotEmpty ||
    home.connectors.isNotEmpty ||
    home.connect.flow != null ||
    home.connect.can != null;

/// Whether the ways to start a flow show beside the home's `flow`: while it
/// has none, or once it ended. A flow that connected leaves them too, for a
/// grant it may not have given.
bool startsAgain(ConnectFlowView? flow) => switch (flow?.state) {
  null ||
  ConnectedConnectState() ||
  ExpiredConnectState() ||
  FailedConnectState() ||
  RejectedConnectState() => true,
  StartingConnectState() ||
  CompletingConnectState() ||
  OpenConnectState() => false,
};

/// Whether `flow` ended with a line saying how, which a step that opens
/// takes away.
bool saysEnded(ConnectFlowView? flow) =>
    flow != null && startsAgain(flow) && flowLine(flow) != null;

/// The line for `flow`, at its provider or service, or none for a flow
/// that connected. A failure's line is its error's.
String? flowLine(ConnectFlowView flow) {
  final at = flow.connector ?? providerName(flow.provider);
  return switch (flow.state) {
    StartingConnectState() || CompletingConnectState() =>
      flow.pasted ? "Connecting…" : "Opening the sign-in…",
    OpenConnectState() => "Finish signing in at $at.",
    ExpiredConnectState() =>
      "The sign-in at $at took too long. Choose $at again to start over.",
    FailedConnectState(:final error) => sentence(error.message),
    RejectedConnectState(:final why) => sentence(
      why ?? "$at refused the sign-in",
    ),
    ConnectedConnectState() => null,
  };
}

/// The line of the home named `home` when it has nothing connected, and is
/// known to connect nothing.
String nothingToConnect(String home) =>
    "$home can't connect mail, calendar or files.";

/// The line of a connection disconnected here, which its provider may still
/// list: it leads to a `link` that removes it there, if there is one.
String disconnectedHere(ConnectionProvider provider, {required bool link}) =>
    "lexe.bot no longer has access, but ${providerName(provider)} may still "
    "list lexe.bot${link ? ":" : "."}";

/// What disconnecting `address` at `provider` does, and to which of the
/// user's other homes, `alsoOn`, connected to the same account.
List<String> disconnectLines(
  String address,
  ConnectionProvider provider,
  List<String> alsoOn,
) {
  final name = providerName(provider);
  const lost =
      "Chats and routines can't use the account until you connect the "
      "account again.";
  // Microsoft has no way for an app to take its own access away.
  if (provider == ConnectionProvider.microsoft) {
    return [
      "lexe.bot loses access to $address. $lost",
      "$name lists lexe.bot until you remove lexe.bot at $name.",
    ];
  }
  return [
    "lexe.bot loses access to $address at $name. $lost",
    if (alsoOn.isNotEmpty)
      "$name ends access for the whole account, so ${listed(alsoOn)} "
          "${alsoOn.length == 1 ? "loses" : "lose"} access too.",
  ];
}

/// `said`, ending in a full stop unless it ends in ".", "!" or "?" already.
/// A home's whys and the core's errors come without one.
String sentence(String said) =>
    said.endsWith(".") || said.endsWith("!") || said.endsWith("?")
    ? said
    : "$said.";

/// Names as a person lists them: `a`, `a and b`, `a, b and c`.
String listed(List<String> names) => names.length < 2
    ? names.join()
    : "${names.take(names.length - 1).join(", ")} and ${names.last}";
