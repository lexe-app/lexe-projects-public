// The words of a model in the pickers: its cost against the cheapest
// model's, which is 1, for a typical turn at list prices, and its price.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show ModelView;

/// Said once over a list of models, if any of them has a cost.
const String costCaption = "Cost against the cheapest model";

/// Said once over a list of models, if any of them has a price.
const String priceCaption = "Prices in credits per million tokens";

/// What is said once over `models`: [costCaption] if any of them has a
/// cost, and [priceCaption] if any has a price.
List<String> captions(List<ModelView> models) => [
  if (models.any((model) => model.relativeCost != null)) costCaption,
  if (models.any((model) => model.price != null)) priceCaption,
];

/// `cost` as a multiplier: to one decimal, a whole number without its
/// `.0`, and from 10 up whole: `1x`, `3.5x`, `12x`.
String costMultiplier(double cost) => "${_costNumber(cost)}x";

/// A model's row as a screen reader says it. A row shown at `1x` is said as
/// the cheapest model's cost, not 1 times it.
String costSpoken(String name, double cost) => switch (_costNumber(cost)) {
  "1" => "$name, the cheapest model's cost",
  final number => "$name, $number times the cheapest model's cost",
};

/// A model's row as a screen reader says it: its name, with its cost as
/// [costSpoken] says it, and its price.
String modelSpoken(String name, double? cost, String? price) => [
  if (cost == null) name else costSpoken(name, cost),
  if (price != null) "$price, in credits per million tokens",
].join(", ");

/// `cost` rounded as [costMultiplier] shows it.
String _costNumber(double cost) {
  final tenths = (cost * 10).round();
  if (tenths >= 100) return "${cost.round()}";
  final (whole, tenth) = (tenths ~/ 10, tenths % 10);
  return tenth == 0 ? "$whole" : "$whole.$tenth";
}
