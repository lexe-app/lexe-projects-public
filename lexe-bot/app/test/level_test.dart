import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CheckingEnclaveCheckView,
        DirectEnclaveCheckView,
        EnclaveCheckView,
        EnclaveReportView,
        FailedEnclaveCheckView,
        HomeKind,
        HomeView,
        MeasurementView,
        ModelView,
        PrivacyLevelView,
        UnknownEnclaveCheckView,
        VerifiedEnclaveCheckView;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/level.dart' show Sheet, turnLevel, whoCanRead;
import 'package:lexe_bot/style.dart' show LxIcons;
import 'package:lexe_bot/widget/level.dart' show levelIcon;

import 'fixtures.dart' show homeAt;

final now = DateTime(2026, 12, 8, 12);
const enclave = "The model runs in a hardware enclave at Tinfoil.";
const tools =
    "What the agent's tools read in this chat goes to the same enclave.";

/// The cloud home, or the laptop, whose way to the models is `level`, as
/// its checker's `enclave` says.
HomeView home(
  HomeKind kind,
  EnclaveCheckView? enclave, [
  PrivacyLevelView? level = PrivacyLevelView.tee,
]) => homeAt(kind, level, enclave: enclave);

ModelView model(PrivacyLevelView level) => ModelView(
  id: "glm-5.3",
  name: "GLM 5.3",
  default_: false,
  relativeCost: null,
  seesImages: false,
  level: level,
);

void main() {
  group("whoCanRead", () {
    test("says when a TEE chat's home last checked the enclave", () {
      final verified = VerifiedEnclaveCheckView(
        report: EnclaveReportView(
          host: "router-0.tinfoil.sh",
          repo: "tinfoilsh/confidential-model-router",
          verifiedAt: DateTime(2026, 12, 8, 9, 2).millisecondsSinceEpoch,
          measurements: const <MeasurementView>[],
        ),
      );
      final sheet = whoCanRead(
        PrivacyLevelView.tee,
        home(HomeKind.cloud, verified),
        now: now,
      );
      expect(sheet.answer, "Only you.");
      expect(sheet.lines, [
        "$enclave Cloud checks that enclave before sending anything. It last "
            "checked on Dec 8, 9:02\u202fAM.",
        tools,
      ]);
      expect(sheet.verification, isTrue);
    });

    test("says the checker's state while it hasn't verified", () {
      String line(EnclaveCheckView check) => whoCanRead(
        PrivacyLevelView.tee,
        home(HomeKind.machine, check),
        now: now,
      ).lines.first;
      const checks =
          "$enclave Work laptop checks that enclave before sending anything.";
      // A computer's report, which nothing vouches for, says it by its name.
      expect(
        line(const CheckingEnclaveCheckView()),
        "$checks Work laptop's checker is verifying Tinfoil's enclave.",
      );
      expect(
        line(const FailedEnclaveCheckView()),
        "$checks Work laptop has no report from its checker. Nothing goes to "
        "a model unchecked, so if the checker has failed, the agent can't "
        "answer until the checker recovers.",
      );
      expect(
        line(const UnknownEnclaveCheckView()),
        "$checks Work laptop reported a state that this version of the app "
        "can't show. Update the app.",
      );
    });

    test("says a TEE chat can't go on on a home that now sends directly", () {
      final direct = home(
        HomeKind.machine,
        const DirectEnclaveCheckView(),
        PrivacyLevelView.unchecked,
      );
      final sheet = whoCanRead(PrivacyLevelView.tee, direct, now: now);
      expect(sheet.answer, "Only you.");
      expect(sheet.lines, [
        "The model ran in a hardware enclave at Tinfoil. Work laptop now sends "
            "to its provider directly, so this chat can't go on there. Start "
            "a new chat to go on.",
        tools,
      ]);
    });

    test("links only a cloud home's TEE chat to what was checked", () {
      final sheet = whoCanRead(
        PrivacyLevelView.tee,
        home(HomeKind.machine, null),
        now: now,
      );
      // With no report, the first sentence alone.
      expect(sheet.lines, [
        "$enclave Work laptop checks that enclave before sending anything.",
        tools,
      ]);
      expect(sheet.verification, isFalse);
    });

    test("says whoever runs the model reads a chat that isn't TEE", () {
      Sheet sheet(PrivacyLevelView level, PrivacyLevelView? home) =>
          whoCanRead(level, homeAt(HomeKind.machine, home));
      const sends =
          "Work laptop sends this chat to the model address it was set up "
          "with. Nothing was checked there.";
      for (final level in [PrivacyLevelView.unchecked, PrivacyLevelView.zdr]) {
        final unchecked = sheet(level, PrivacyLevelView.unchecked);
        expect(unchecked.answer, "You, and whoever runs the model.");
        expect(unchecked.lines, [sends]);
        expect(unchecked.verification, isFalse);
      }
      expect(sheet(PrivacyLevelView.zdr, PrivacyLevelView.tee).lines, [sends]);
    });

    test("says an unchecked chat went unchecked, of a home that checks now, "
        "or may", () {
      for (final level in [PrivacyLevelView.tee, null]) {
        final sheet = whoCanRead(
          PrivacyLevelView.unchecked,
          homeAt(HomeKind.machine, level),
        );
        expect(sheet.lines, [
          "Earlier messages in this chat went from Work laptop to the model "
              "address it was set up with. Nothing was checked there.",
        ], reason: "$level");
      }
      // A home the client doesn't know, in the sentence's middle.
      expect(whoCanRead(PrivacyLevelView.unchecked, null).lines, [
        "Earlier messages in this chat went from the chat's home to the "
            "model address it was set up with. Nothing was checked there.",
      ]);
    });
  });

  group("turnLevel", () {
    test("is the least private of the home's way and the model's", () {
      final tee = home(HomeKind.cloud, null);
      final direct = home(HomeKind.machine, null, PrivacyLevelView.unchecked);
      expect(turnLevel(model(PrivacyLevelView.tee), tee), PrivacyLevelView.tee);
      expect(turnLevel(model(PrivacyLevelView.zdr), tee), PrivacyLevelView.zdr);
      expect(
        turnLevel(model(PrivacyLevelView.tee), direct),
        PrivacyLevelView.unchecked,
      );
    });

    test("in a chat with a level, is no more private than the chat", () {
      final tee = home(HomeKind.cloud, null);
      PrivacyLevelView? level(PrivacyLevelView of, PrivacyLevelView chat) =>
          turnLevel(model(of), tee, chat: chat);
      expect(
        level(PrivacyLevelView.tee, PrivacyLevelView.unchecked),
        PrivacyLevelView.unchecked,
      );
      expect(
        level(PrivacyLevelView.tee, PrivacyLevelView.zdr),
        PrivacyLevelView.zdr,
      );
      expect(
        level(PrivacyLevelView.zdr, PrivacyLevelView.tee),
        PrivacyLevelView.zdr,
      );
      expect(
        level(PrivacyLevelView.tee, PrivacyLevelView.tee),
        PrivacyLevelView.tee,
      );
    });

    test("is unknown while the home's way is", () {
      expect(turnLevel(model(PrivacyLevelView.tee), null), isNull);
      final unknown = home(HomeKind.machine, null, null);
      expect(turnLevel(model(PrivacyLevelView.tee), unknown), isNull);
      expect(
        turnLevel(
          model(PrivacyLevelView.tee),
          unknown,
          chat: PrivacyLevelView.unchecked,
        ),
        isNull,
      );
    });
  });

  test("a lock is closed for TEE alone", () {
    expect(levelIcon(PrivacyLevelView.tee), LxIcons.lock);
    expect(levelIcon(PrivacyLevelView.zdr), LxIcons.lockOpen);
    expect(levelIcon(PrivacyLevelView.unchecked), LxIcons.lockOpen);
  });
}
