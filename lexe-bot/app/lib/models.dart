// The models a picker offers, and its words: why some models are missing,
// and each one's price against the cheapest model's, which is 1, for a
// typical turn at list prices.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show CreditsView, ModelView, PrivacyLevelView;

/// Said once over a list of models.
const String modelsCaption =
    "Where are Claude and GPT? We offer only models that run in secure "
    "hardware, where nobody else can read your chats.";

/// Whether any of `models` has a price. None has before the server first
/// reads them, nor from a server that reads none.
bool hasPrices(List<ModelView> models) =>
    models.any((model) => model.price != null);

/// The models and plan restrictions the client currently reports.
class ModelOptions {
  ModelOptions(this.models, CreditsView? credits)
    : free = credits?.free != null || models.any((m) => m.withPlan != null);

  final List<ModelView> models;

  // A one-model catalog has no other row to mark "With a plan".
  final bool free;

  /// Older catalogs can leave several models unmarked. Count them all
  /// before filtering by price or privacy.
  late final ModelView? available = this.free ? this._freeModel() : null;

  ModelView? _freeModel() {
    final only = this.models.where((m) => m.withPlan == null).singleOrNull;
    return only?.level == PrivacyLevelView.tee ? only : null;
  }

  bool canPick(String id) => !this.free || id == this.available?.id;

  /// Check a menu result against the current catalog and price filter.
  bool offers(String id, String? picked) {
    if (this.free) return this.canPick(id);
    return modelChoices(this.models, picked).any((m) => m.id == id);
  }
}

/// Keep both a draft's old pick and its Free replacement after a lapse,
/// even if one has no price.
List<ModelView> modelChoices(
  List<ModelView> models,
  String? picked, {
  String? available,
}) => hasPrices(models)
    ? [
        for (final m in models)
          if (m.price != null || m.id == picked || m.id == available) m,
      ]
    : models;

/// What a picker's row ends with: `Cheapest` where `model`'s cost against
/// the cheapest model's shows as `1x`, else `3.5x the price`. Nothing
/// without a price that another compares with.
String? relativePrice(ModelView model) {
  final cost = model.relativeCost;
  if (cost == null) return null;
  final multiplier = costMultiplier(cost);
  return multiplier == "1x" ? "Cheapest" : "$multiplier the price";
}

/// `cost` as a multiplier: to one decimal, a whole number without its
/// `.0`, and from 10 up whole: `1x`, `3.5x`, `12x`.
String costMultiplier(double cost) {
  final tenths = (cost * 10).round();
  if (tenths >= 100) return "${cost.round()}x";
  final (whole, tenth) = (tenths ~/ 10, tenths % 10);
  return tenth == 0 ? "${whole}x" : "$whole.${tenth}x";
}
