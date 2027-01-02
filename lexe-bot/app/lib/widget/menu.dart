// A "more" button's menu of actions.

import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart' show LxIcons, LxPalette, Space;

/// What a [MoreMenu] does: `label`, by `icon` or by what is `drawn` for one,
/// in the error color if it's `destructive`.
class MoreMenuItem {
  const MoreMenuItem(
    IconData this.icon,
    this.label,
    this.onSelected, {
    this.destructive = false,
  }) : this.drawn = null;

  const MoreMenuItem.drawn(
    Widget this.drawn,
    this.label,
    this.onSelected, {
    this.destructive = false,
  }) : this.icon = null;

  final IconData? icon;
  final Widget? drawn;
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
    this.icon = LxIcons.more,
    this.color,
    this.iconSize,
    this.visualDensity,
    this.style,
    this.focusOnOpen = false,
    this.onOpened,
    this.onClosed,
  });

  final String tooltip;
  final List<MoreMenuItem> items;
  final IconData icon;
  final Color? color;
  final double? iconSize;
  final VisualDensity? visualDensity;

  /// The trigger's style, which takes precedence over `visualDensity`.
  final ButtonStyle? style;

  /// Gives the trigger focus before the menu opens.
  final bool focusOnOpen;
  final VoidCallback? onOpened;
  final VoidCallback? onClosed;

  @override
  Widget build(BuildContext context) => this.focusOnOpen
      ? Focus(
          canRequestFocus: false,
          child: Builder(
            builder: (context) => this.button(context, () {
              // Remember the trigger in the route's focus history.
              Focus.of(
                context,
              ).traversalDescendants.firstOrNull?.requestFocus();
              this.onOpened?.call();
            }),
          ),
        )
      : this.button(context, this.onOpened);

  Widget button(BuildContext context, VoidCallback? onOpened) {
    final p = LxPalette.of(context);
    return PopupMenuButton<VoidCallback>(
      tooltip: this.tooltip,
      icon: Icon(this.icon, color: this.color),
      iconSize: this.iconSize,
      style:
          this.style ?? IconButton.styleFrom(visualDensity: this.visualDensity),
      position: PopupMenuPosition.under,
      onOpened: onOpened,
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
                IconTheme.merge(
                  data: IconThemeData(
                    size: 18,
                    color: item.onSelected == null
                        ? p.fgTertiary
                        : item.destructive
                        ? p.error
                        : p.fgSecondary,
                  ),
                  child: item.drawn ?? Icon(item.icon),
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
