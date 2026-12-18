// The secrets a cloud home keeps for its agent, in words: their uses, a
// change's wait and refusals.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ConnectingHomeState,
        CreditsView,
        FailedHomeState,
        FailedSecretChangeState,
        HaltedHomeState,
        HomeView,
        NoComputerHomeState,
        OfflineHomeState,
        OnlineHomeState,
        SecretChangeView,
        SecretFieldView,
        SecretUseView,
        SecretView,
        UnpairedHomeState,
        UnreachableHomeState,
        WakingHomeState;
import 'package:lexe_bot/connections.dart' show listed;
import 'package:lexe_bot/widget/homes.dart' show unreachableWords, wakeRefused;

/// A use the form that adds a secret offers, with its honest line.
typedef SecretUseChoice = ({SecretUseView use, String label, String line});

/// The uses the form offers.
const List<SecretUseChoice> secretUses = [
  (
    use: SecretUseView.request,
    label: "In requests to sites I name",
    line:
        "The agent never sees the secret. lexe.bot makes the request and "
        "passes the answer to the agent.",
  ),
  (
    use: SecretUseView.program,
    label: "In programs on the computer",
    line:
        "lexe.bot keeps the secret out of the chat and the copy of your "
        "chats. A program the agent writes could still print or send the "
        "secret.",
  ),
  (
    use: SecretUseView.page,
    label: "Typed into a page",
    line:
        "lexe.bot types the secret into a field for your agent, only on the "
        "sites you name. Your agent doesn't see the secret, but a command it "
        "runs could read the secret from the browser afterwards.",
  ),
];

/// What `secret` is for, in words: "In requests to a.com and b.com".
String usesLine(SecretView secret) {
  final uses = [
    for (final use in secret.uses)
      switch (use) {
        SecretUseView.request => "requests to ${listed(secret.sites)}",
        SecretUseView.program => "programs on the computer",
        SecretUseView.page => "pages on ${listed(secret.sites)}",
        SecretUseView.unknown => null,
      },
  ].nonNulls.toList();
  return "In ${uses.isEmpty ? "a use this version doesn't know" : listed(uses)}";
}

/// The refusal of `change` that is about `field`, if it is one.
String? fieldError(SecretChangeView? change, SecretFieldView? field) =>
    switch (change?.state) {
      FailedSecretChangeState(field: final of, :final why) when of == field =>
        why,
      _ => null,
    };

/// What a change of `home`'s secrets waits for while it saves: nothing
/// while the home is online, as the Files page shows its files.
String? savingWait(HomeView home, CreditsView? credits) {
  final name = home.name;
  final saves = "$name saves the change once it wakes.";
  return switch (home.state) {
    OnlineHomeState() || HaltedHomeState() => null,
    AsleepHomeState() when wakeRefused(home, credits) =>
      "$name is asleep. ${credits?.whyOutMessage ?? saves}",
    AsleepHomeState() => "$name is asleep. $saves",
    WakingHomeState() =>
      "$name is waking. $name saves the change once it's up.",
    ConnectingHomeState() => "Connecting to $name…",
    UnreachableHomeState() => unreachableWords(home),
    OfflineHomeState() =>
      "$name is offline. $name saves the change once it's back.",
    UnpairedHomeState() =>
      "Pair this device with $name to change $name's secrets.",
    NoComputerHomeState() =>
      "$name has no computer yet. $name saves the change once it has a "
          "computer.",
    FailedHomeState(:final error) =>
      "$name didn't start. Reason: ${error.message}",
  };
}
