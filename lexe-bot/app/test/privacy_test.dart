import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/privacy.dart';

import 'composer_test.dart' show models;
import 'fixtures.dart' show homeAt, homes;
import 'free_models_test.dart' show direct;

const tee = rs.PrivacyLevelView.tee;
const fixed = rs.FixedModelChoiceView(model: "bay");
const last = rs.LastUsedModelChoiceView(model: "bay");

rs.PrivacyView prefs({bool locked = true, bool? pending}) => rs.PrivacyView(
  teeOnly: locked,
  nonTeeMemory: false,
  warnOnSwitch: true,
  unlockedModel: fixed,
  lockedModelFixed: false,
  nonTeeMemoryAllowed: false,
  asked: rs.PrivacyValuesView(
    teeOnly: pending ?? locked,
    nonTeeMemory: false,
    warnOnSwitch: true,
    unlockedModel: fixed,
  ),
  inForce: rs.PrivacyRestrictionsView(
    teeOnly: locked || pending == true,
    warnOnSwitch: true,
    nonTeeMemoryAllowed: false,
  ),
  seen: "shown",
  lastEdit: pending == null
      ? null
      : rs.PrivacyEditView(
          change: rs.TeeOnlyPrivacyChangeView(value: pending),
          outcome: rs.PrivacyEditOutcome.pending,
        ),
);

void main() {
  final cloud = homeAt(rs.HomeKind.cloud, tee, enforces: true);
  final laptop = homeAt(rs.HomeKind.machine, direct.level, enforces: true);

  test("every visible home must report enforcement", () {
    expect(allHomesEnforce([]), isFalse);
    expect(allHomesEnforce([cloud, homes.last]), isFalse);
    expect(allHomesEnforce([cloud]), isTrue);
    expect(allHomesEnforce([cloud, laptop]), isTrue);
  });

  test("only a visible, unlocked paid default overrides the model", () {
    final off = prefs(locked: false);
    expect(unlockedDefault(null, free: false), isNull);
    expect(unlockedDefault(prefs(), free: false), isNull);
    expect(unlockedDefault(off, free: true), isNull);
    expect(unlockedDefault(off, free: false), "bay");
    expect(unlockedChoice(fixed, null), last);
    expect(unlockedChoice(last, "bay"), fixed);
    const unset = rs.UnsetModelChoiceView();
    expect(unlockedChoice(unset, null), unset);
  });

  test("the destination takes precedence over the model", () {
    final unknown = homeAt(rs.HomeKind.cloud, null, enforces: true);
    expect(sendHold(unknown, null, models, null), SendHold.waiting);
    expect(sendHold(laptop, prefs(), models, "gone"), SendHold.route);
    expect(sendHold(homes.last, prefs(), models, "gone"), isNull);
    expect(sendHold(null, prefs(), models, "gone"), isNull);
  });

  test("requires one exact TEE listing even when a fallback exists", () {
    final catalog = [models.first, direct];
    SendHold? hold(String? id) => sendHold(cloud, prefs(), catalog, id);
    expect(hold("gone"), SendHold.unknown);
    expect(hold(null), SendHold.unknown);
    expect(hold(direct.id), SendHold.model);
    expect(hold(models.first.id), isNull);
    expect(sendHold(cloud, prefs(), models, null), isNull);
    expect(
      sendHold(cloud, prefs(), [...models, direct], direct.id),
      SendHold.unknown,
    );
  });

  test("holds through an unlock and from the start of a restriction", () {
    SendHold? hold(rs.PrivacyView? p) =>
        sendHold(cloud, p, [direct], direct.id);
    expect(hold(null), SendHold.model);
    expect(hold(prefs(pending: false)), SendHold.model);
    expect(hold(prefs(locked: false)), isNull);
    expect(hold(prefs(locked: false, pending: true)), SendHold.model);
  });

  test("filters ambiguous, unchecked and non-TEE choices", () {
    const unchecked = rs.ModelView(
      id: "unchecked",
      name: "Unknown",
      default_: false,
      seesImages: false,
      level: rs.PrivacyLevelView.unchecked,
    );
    expect(privacyModels([...models, direct, unchecked], locked: false), [
      models.first,
    ]);
    final catalog = [models.first, direct];
    expect(privacyModels(catalog, locked: true), [models.first]);
    expect(privacyModels(catalog, locked: false), catalog);
  });
}
