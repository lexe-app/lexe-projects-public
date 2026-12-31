// Account privacy controls and the next turn's eligibility.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;

bool allHomesEnforce(List<rs.HomeView> homes) =>
    homes.isNotEmpty && homes.every((home) => home.enforcesTeeOnly);

rs.PrivacyChangeView? pendingEdit(rs.PrivacyView prefs) {
  final edit = prefs.lastEdit;
  return edit?.outcome == rs.PrivacyEditOutcome.pending ? edit?.change : null;
}

String? unlockedDefault(rs.PrivacyView? visible, {required bool free}) {
  if (visible == null || visible.teeOnly || free) return null;
  return switch (visible.unlockedModel) {
    rs.UnsetModelChoiceView() => null,
    rs.LastUsedModelChoiceView(:final model) ||
    rs.FixedModelChoiceView(:final model) => model,
  };
}

rs.ModelChoiceView unlockedChoice(rs.ModelChoiceView previous, String? id) {
  if (id != null) return rs.FixedModelChoiceView(model: id);
  if (previous case rs.FixedModelChoiceView(:final model)) {
    return rs.LastUsedModelChoiceView(model: model);
  }
  return previous;
}

List<rs.ModelView> privacyModels(
  List<rs.ModelView> models, {
  required bool locked,
}) {
  final ids = <String>{};
  final duplicates = <String>{
    for (final m in models)
      if (!ids.add(m.id)) m.id,
  };
  return [
    for (final m in models)
      if (m.id.isNotEmpty &&
          !duplicates.contains(m.id) &&
          (m.level == rs.PrivacyLevelView.tee ||
              (!locked && m.level == rs.PrivacyLevelView.zdr)))
        m,
  ];
}

/// A pending restriction takes effect immediately. An unlock waits for the log.
bool teeRequired(rs.HomeView? home, rs.PrivacyView? prefs) =>
    home?.enforcesTeeOnly == true &&
    (prefs == null ||
        prefs.teeOnly ||
        pendingEdit(prefs) == const rs.TeeOnlyPrivacyChangeView(value: true));

enum SendHold { waiting, route, unknown, model }

/// The picker can show a fallback, and the chat level describes past turns.
/// Check the destination and the exact model the next turn requests.
SendHold? sendHold(
  rs.HomeView? home,
  rs.PrivacyView? prefs,
  List<rs.ModelView> models,
  String? id,
) {
  if (!teeRequired(home, prefs)) return null;
  if (home?.level == null) return SendHold.waiting;
  if (home?.level != rs.PrivacyLevelView.tee) return SendHold.route;

  final model = models
      .where((m) => id == null ? m.default_ : m.id == id)
      .singleOrNull;
  if (model == null) return SendHold.unknown;
  return model.level == rs.PrivacyLevelView.tee ? null : SendHold.model;
}
