// What a machine home's sandbox means for the agent's programs there: from
// hand-made homes, and from the fake's, over the real core.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ComputerView,
        HomeConnectView,
        HomeFilesView,
        HomeKind,
        HomeSecretsView,
        HomeView,
        InForceSandboxView,
        MemoryView,
        OffSandboxView,
        OnlineHomeState,
        PlainNewChatView,
        SandboxView,
        UnknownSandboxView;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/settings.dart' show sandboxLine, stillAsking;
import 'package:lexe_bot/store.dart' show ClientStore;

import 'fake.dart';

HomeView home(SandboxView? sandbox, [String name = "Work laptop"]) => HomeView(
  id: name,
  kind: sandbox == null ? HomeKind.cloud : HomeKind.machine,
  name: name,
  selected: false,
  connections: const [],
  connectors: const [],
  connect: const HomeConnectView(),
  newChat: const PlainNewChatView(suggestions: []),
  files: const HomeFilesView(changesFiles: false, hasTrash: false),
  memory: const MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
  secrets: const HomeSecretsView(kept: [], setsUses: false),
  state: const OnlineHomeState(computer: ComputerView.ready),
  sandbox: sandbox,
);

OffSandboxView off(
  String why, [
  List<String> asks = const ["shell", "search"],
]) => OffSandboxView(why: why, asks: asks);

void main() {
  group("sandboxLine", () {
    test("says a sandbox in force", () {
      expect(
        sandboxLine(home(const InForceSandboxView())),
        "On Work laptop, the agent runs programs in a sandbox.",
      );
    });

    test("says why there is none, and which tools ask", () {
      expect(
        sandboxLine(home(off("bubblewrap (bwrap) isn't installed"))),
        "On Work laptop, the agent runs programs without a sandbox, so it asks "
        "before each use of shell and search. Reason: bubblewrap (bwrap) isn't "
        "installed.",
      );
      // A reason keeps the mark it ends with.
      expect(
        sandboxLine(home(off(" sandbox-exec fails: denied. "))),
        "On Work laptop, the agent runs programs without a sandbox, so it asks "
        "before each use of shell and search. Reason: sandbox-exec fails: "
        "denied.",
      );
      expect(
        sandboxLine(home(off("denied!", ["shell"]))),
        "On Work laptop, the agent runs programs without a sandbox, so it asks "
        "before each use of shell. Reason: denied!",
      );
      expect(
        sandboxLine(home(off("none", ["a", "b", "c"]))),
        "On Work laptop, the agent runs programs without a sandbox, so it asks "
        "before each use of a, b and c. Reason: none.",
      );
      expect(
        sandboxLine(home(off("none.", []))),
        "On Work laptop, the agent "
        "runs programs without a "
        "sandbox. Reason: none.",
      );
    });

    test("says nothing it can't vouch for", () {
      expect(sandboxLine(home(const UnknownSandboxView())), isNull);
      expect(sandboxLine(home(null, "Cloud")), isNull);
    });
  });

  test("stillAsking names each machine home whose tools still ask", () {
    final homes = [
      home(null, "Cloud"),
      home(const InForceSandboxView(), "Desk"),
      home(off("none")),
      home(const UnknownSandboxView(), "Old box"),
    ];
    expect(stillAsking(homes), [
      "On Work laptop, the agent runs programs without a sandbox, so it still "
          "asks before each use of shell and search.",
    ]);
    expect(stillAsking([home(const InForceSandboxView())]), isEmpty);
    expect(
      stillAsking([
        home(off("none", ["shell"])),
      ]),
      [
        "On Work laptop, the agent runs programs without a sandbox, so it "
            "still asks before each use of shell.",
      ],
    );
  });

  group("a machine home's sandbox on the fake", () {
    /// The fake's store, once the laptop is online.
    Future<ClientStore> start(String scenario) async {
      final store = startFake(scenario);
      await until(
        () => store.homes.value.any(
          (home) => home.name == "Work laptop" && home.state is OnlineHomeState,
        ),
      );
      return store;
    }

    HomeView named(ClientStore store, String name) =>
        store.homes.value.firstWhere((home) => home.name == name);

    test("says the laptop's programs are sandboxed", () async {
      final store = await start("sandbox_in_force");
      await until(
        () =>
            sandboxLine(named(store, "Work laptop")) ==
            "On Work laptop, the agent runs programs in a sandbox.",
      );
      expect(sandboxLine(named(store, "Cloud")), isNull);
      expect(stillAsking(store.homes.value), isEmpty);
    });

    test("says why it has none, and what asks", () async {
      final store = await start("sandbox_off");
      await until(
        () =>
            sandboxLine(named(store, "Work laptop")) ==
            "On Work laptop, the agent runs programs without a sandbox, so it "
                "asks before each use of shell and search. Reason: bubblewrap "
                "can't run here: user namespaces are off.",
      );
      expect(stillAsking(store.homes.value), [
        "On Work laptop, the agent runs programs without a sandbox, so it "
            "still asks before each use of shell and search.",
      ]);
    });

    test("says nothing of a home that hasn't said", () async {
      final store = startFake("signed_in");
      await until(() => store.homes.value.length == 2);
      expect(store.homes.value.map(sandboxLine), [null, null]);
    });
  });
}
