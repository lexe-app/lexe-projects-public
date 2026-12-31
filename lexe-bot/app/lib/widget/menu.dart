// A "more" button's menu of actions.

import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart' show LxIcons, LxPalette, Space;

/// What a [MoreMenu] does: `label`, by `icon`, in the error color if it's
/// `destructive`.
class MoreMenuItem {
  const MoreMenuItem(
    this.icon,
    this.label,
    this.onSelected, {
    this.destructive = false,
  });

  final IconData icon;
  final String label;
  final VoidCallback? onSelected;
  final bool destructive;
}

/// A menu of `items` behind a "more" button. `onClosed` fires whether or not
/// an item was chosen.
class MoreMenu extends StatelessWidget {
  const MoreMenu({
    super.key,
    required this.tooltip,
    required this.items,
    this.color,
    this.iconSize,
    this.visualDensity,
    this.style,
    this.onOpened,
    this.onClosed,
  });

  final String tooltip;
  final List<MoreMenuItem> items;
  final Color? color;
  final double? iconSize;
  final VisualDensity? visualDensity;

  /// The trigger's style, which takes precedence over `visualDensity`.
  final ButtonStyle? style;
  final VoidCallback? onOpened;
  final VoidCallback? onClosed;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return PopupMenuButton<VoidCallback>(
      tooltip: this.tooltip,
      icon: Icon(LxIcons.more, color: this.color),
      iconSize: this.iconSize,
      style:
          this.style ?? IconButton.styleFrom(visualDensity: this.visualDensity),
      position: PopupMenuPosition.under,
      onOpened: this.onOpened,
      onCanceled: this.onClosed,
      onSelected: (selected) {
        this.onClosed?.call();
        selected();
      },
      itemBuilder: (context) => [
        for (final item in this.items)
          PopupMenuItem(
            value: item.onSelected,
            enabled: item.onSelected != null,
            child: Row(
              children: [
                Icon(
                  item.icon,
                  size: 18,
                  color: item.onSelected == null
                      ? p.fgTertiary
                      : item.destructive
                      ? p.error
                      : p.fgSecondary,
                ),
                const SizedBox(width: Space.s300),
                Flexible(
                  child: Text(
                    item.label,
                    style: TextStyle(color: item.destructive ? p.error : null),
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}
