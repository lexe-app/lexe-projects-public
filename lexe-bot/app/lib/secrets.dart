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
        "The agent never sees it. lexe.bot makes the request and gives the "
        "agent the answer.",
  ),
  (
    use: SecretUseView.program,
    label: "In programs on the computer",
    line:
        "Kept out of the chat and the log. A program the agent writes could "
        "still print it or send it.",
  ),
  (
    use: SecretUseView.page,
    label: "Typed into a page",
    line:
        "lexe.bot types it into a field for your agent, only on the sites you "
        "name. Your agent doesn't see it, but a command it runs could read it "
        "from the browser afterwards.",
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
  return switch (home.state) {
    OnlineHomeState() || HaltedHomeState() => null,
    AsleepHomeState() when wakeRefused(home, credits) =>
      "$name is asleep. ${credits?.whyOutMessage ?? "It saves the change once it wakes."}",
    AsleepHomeState() => "$name is asleep. It saves the change once it wakes.",
    WakingHomeState() => "$name is waking. It saves the change once it's up.",
    ConnectingHomeState() => "Connecting to $name…",
    UnreachableHomeState() => unreachableWords(home),
    OfflineHomeState() =>
      "$name is offline. It saves the change once it's back.",
    UnpairedHomeState() => "Pair this device with $name to change its secrets.",
    NoComputerHomeState() =>
      "$name has no computer yet. It saves the change once it has one.",
    FailedHomeState(:final error) => "$name didn't start: ${error.message}",
  };
}
