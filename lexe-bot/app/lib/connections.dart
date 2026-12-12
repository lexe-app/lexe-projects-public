// The words and decisions of connections to the user's mail, calendar and
// files: the agent's offer to connect one in a chat, and each home's
// connections in Settings.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CompletingConnectState,
        ConnectFlowView,
        ConnectState,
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

/// A grant's chip at `provider`, which names its drive for files.
String grantLabel(ConnectionProvider provider, Grant grant) =>
    switch ((provider, grant)) {
      (ConnectionProvider.google, Grant.files) => "Drive",
      (ConnectionProvider.microsoft, Grant.files) => "OneDrive",
      _ => grantsWords([grant]),
    };

/// What the form asks a provider for until the user ticks a chip there: its
/// one grant, else all but files, which the user ticks to let the agent in
/// their drive.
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

/// What the agent can do with `grant` once it is connected.
String offerLine(Grant grant) => switch (grant) {
  Grant.mail =>
    "The agent can read your mail and write drafts, and always asks before "
        "it sends one.",
  Grant.calendar => "The agent can read your calendar and change its events.",
  Grant.files =>
    "The agent can find and read your files, and add new ones. It never "
        "changes or deletes one.",
};

/// The button that shows the step before a sign-in at `provider`.
String continueWith(ConnectionProvider provider) =>
    "Continue with ${providerName(provider)}";

/// lexe.bot's privacy policy, which the step before a sign-in links to, as
/// does the step before an account's first use on a device.
const String privacyPolicy = "https://lexe.bot/privacy";

/// lexe.bot's terms, which the step before an account's first use on a
/// device links to.
const String terms = "https://lexe.bot/terms";

/// What the step before `provider`'s sign-in says of connecting `grants`:
/// what the agent can do with each, then who keeps the access and where what
/// the agent reads goes, as Google asks before its consent screen.
({String title, List<String> lines}) disclosure(
  ConnectionProvider provider,
  List<Grant> grants,
) => (
  title: "Before you continue to ${providerName(provider)}",
  lines: [
    for (final grant in Grant.values)
      if (grants.contains(grant)) offerLine(grant),
    ..._disclosed,
  ],
);

/// What the step says of every connection. Only a cloud home connects, and
/// its model is Tinfoil's, behind its host's checker.
const List<String> _disclosed = [
  "The access goes to your cloud home, inside a confidential VM. Lexe's "
      "servers keep it only sealed and can't use it.",
  "To answer you, the agent passes what it reads to the AI model, which "
      "runs in a hardware enclave at Tinfoil. Neither Tinfoil nor Lexe can "
      "read it.",
  "Nothing you connect is used for ads or to train a model. You can "
      "disconnect in Settings at any time.",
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

/// The line for a flow `state` at `provider`, or none for a flow that
/// connected. A failure's line is its error's.
String? flowLine(ConnectionProvider provider, ConnectState state) =>
    switch (state) {
      StartingConnectState() ||
      CompletingConnectState() => "Opening the sign-in",
      OpenConnectState() => "Finish signing in at ${providerName(provider)}",
      ExpiredConnectState() => "The sign-in expired",
      FailedConnectState(:final error) => sentence(error.message),
      RejectedConnectState(:final why) => sentence(
        why ?? "${providerName(provider)} refused the sign-in",
      ),
      ConnectedConnectState() => null,
    };

/// The line of a home that has nothing connected, and is known to connect
/// nothing.
const String nothingToConnect =
    "This home can't connect mail, calendar or files.";

/// The line of a connection disconnected here, which its provider may still
/// list: it leads to a `link` that removes it there, if there is one.
String disconnectedHere(ConnectionProvider provider, {required bool link}) =>
    "Disconnected here. ${providerName(provider)} may still list "
    "lexe.bot${link ? ":" : "."}";

/// What disconnecting `address` at `provider` does, and to which of the
/// user's other homes, `alsoOn`, connected to the same account.
List<String> disconnectLines(
  String address,
  ConnectionProvider provider,
  List<String> alsoOn,
) {
  final name = providerName(provider);
  const lost = "and chats that used it can't any more.";
  // Microsoft has no way for an app to take its own access away.
  if (provider == ConnectionProvider.microsoft) {
    return [
      "lexe.bot forgets its access to $address, $lost",
      "$name lists lexe.bot until you remove it there.",
    ];
  }
  return [
    "lexe.bot's access to $address is taken away at $name, $lost",
    if (alsoOn.isNotEmpty)
      "$name ends access for the whole account, so ${listed(alsoOn)} "
          "${alsoOn.length == 1 ? "loses" : "lose"} it too.",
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
