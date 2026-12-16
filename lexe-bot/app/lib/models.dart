// The models a picker offers, and its words: why some models are missing,
// and each one's price against the cheapest model's, which is 1, for a
// typical turn at list prices.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show ModelView;

/// Said once over a list of models.
const String modelsCaption =
    "Where are Claude and GPT? We offer only models that run in secure "
    "hardware, where nobody else can read your chats.";

/// Whether any of `models` has a price. None has before the server first
/// reads them, nor from a server that reads none.
bool hasPrices(List<ModelView> models) =>
    models.any((model) => model.price != null);

/// Those of `models` to choose from, where `picked` is the chosen one's id.
/// A model without a price isn't offered while others have one, but stays
/// while it is the chosen one, so that the choice shows.
List<ModelView> modelChoices(List<ModelView> models, String? picked) =>
    hasPrices(models)
    ? [
        for (final model in models)
          if (model.price != null || model.id == picked) model,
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
