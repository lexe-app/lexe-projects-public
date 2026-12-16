// The words of a model in the pickers: why some models are missing, and
// each one's price against the cheapest model's, which is 1, for a typical
// turn at list prices.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show ModelView;

/// Said once over a list of models.
const String modelsCaption =
    "Where are Claude and GPT? We offer only models that run in secure "
    "hardware, where nobody else can read your chats.";

/// What a picker's row ends with: `Cheapest` where `model`'s cost against
/// the cheapest model's shows as `1x`, else `3.5x the price`, and
/// `No price yet` without a price. Nothing for a price that no other
/// compares with.
String? relativePrice(ModelView model) {
  if (model.price == null) return "No price yet";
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
