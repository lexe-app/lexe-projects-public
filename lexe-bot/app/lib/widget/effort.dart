// The composer's menu of reasoning efforts, how hard the model thinks.

import 'package:flutter/material.dart';
import 'package:lexe_bot/widget/pick_menu.dart'
    show PickMenu, PickPlacement, PickRow, PickWaits;

/// Picks a reasoning effort: "Default", which leaves it to the model, or one
/// of `efforts`, the levels the model takes. Absent for a model with none.
class EffortPicker extends StatelessWidget {
  const EffortPicker({
    super.key,
    required this.efforts,
    required this.effort,
    this.waits,
    this.placement = PickPlacement.regular,
    required this.onSelected,
  });

  final List<String> efforts;

  /// The picked level. None, or one not in [efforts], is "Default".
  final String? effort;

  /// What the menu waits on, if it waits.
  final PickWaits? waits;

  /// Where this picker goes in the composer.
  final PickPlacement placement;

  /// Called with the level, or null for "Default".
  final ValueChanged<String?> onSelected;

  static const String label = "Reasoning effort";

  /// `effort` for the user: the model's own name for it, capitalized.
  static String nameOf(String? effort) => switch (effort) {
    null => "Default",
    "" => "",
    _ => effort[0].toUpperCase() + effort.substring(1),
  };

  @override
  Widget build(BuildContext context) {
    if (this.efforts.isEmpty) return const SizedBox.shrink();
    final picked = this.efforts.contains(this.effort) ? this.effort : null;
    return PickMenu(
      placement: this.placement,
      label: label,
      shortLabel: "Effort",
      picked: nameOf(picked),
      caption: label,
      waits: this.waits,
      children: [
        for (final effort in [null, ...this.efforts])
          PickRow(
            key: ValueKey(effort),
            checked: effort == picked,
            onPick: () => this.onSelected(effort),
            child: Text(nameOf(effort)),
          ),
      ],
    );
  }
}
