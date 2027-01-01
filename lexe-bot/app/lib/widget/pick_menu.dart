// The composer's quiet menus, which pick one of a few choices: a pill naming
// the picked one, the menu it opens, a choice's row, and a caption over them.

import 'dart:math' show max, min;

import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show Spinner, hideTextSelectionOverlay, textWidths;

/// What a [PickMenu] waits on while it can't be opened: a pick on its way,
/// which it names already, or what it can't name yet.
enum PickWaits { named, unnamed }

/// The phone composer's one-row pills, or its two rows with adjacent labels.
enum PickPlacement { regular, inline, top, bottom, compact }

/// A quiet pill naming what is picked, whose menu changes it. The menu opens
/// upward, so neither the screen's edge nor the keyboard under the composer
/// covers it, and a long one scrolls. A pill short of room cuts its name.
///
/// While it waits, it can't be opened, and a loading circle takes its
/// chevron's place. It keeps its size, its place and the focus: unnamed, the
/// name is unseen, and keeps its room.
class PickMenu extends StatefulWidget {
  const PickMenu({
    super.key,
    required this.label,
    required this.picked,
    this.caption,
    this.enabled = true,
    this.waits,
    this.touchTarget = false,
    this.placement = PickPlacement.regular,
    this.shortLabel,
    required this.children,
  });

  /// What the menu picks, for the pill's tooltip and screen readers.
  final String label;

  /// The picked choice's name.
  final String picked;

  /// Over the choices, ruled apart.
  final String? caption;
  final bool enabled;

  /// What it waits on, if it waits.
  final PickWaits? waits;
  final bool touchTarget;

  /// Where this pill goes in the composer's controls.
  final PickPlacement placement;

  /// Names the menu when the picked choice won't fit in a compact pill.
  final String? shortLabel;

  /// The menu's items, mostly [PickRow]s.
  final List<Widget> children;

  /// The style of the menu's items.
  static ButtonStyle itemStyle(BuildContext context) {
    final p = LxPalette.of(context);
    return MenuItemButton.styleFrom(
      foregroundColor: p.foreground,
      iconColor: p.foreground,
      textStyle: context.fonts.fontUI.copyWith(fontSize: Fonts.size200),
    );
  }

  @override
  State<PickMenu> createState() => _PickMenuState();
}

class _PickMenuState extends State<PickMenu> {
  /// The room a menu gets at the default text size, if the screen has it.
  static const double least = 128;

  final MenuController menu = MenuController();

  /// The room the menu leaves free, before adding the window's bottom inset.
  EdgeInsets reserved = const EdgeInsets.all(Space.s200);

  /// How far right of the pill's left edge the menu starts; negative for a
  /// pill too near the screen's right edge.
  double shift = 0;

  @override
  void didUpdateWidget(PickMenu old) {
    super.didUpdateWidget(old);
    // It is never open while it waits.
    if (this.widget.waits != null && this.menu.isOpen) this.menu.close();
  }

  /// Opens the menu from `pill`, upward if there is more room above it than
  /// below, or closes it. A press opens nothing while it waits.
  void toggle(BuildContext pill) {
    final menu = this.menu;
    if (menu.isOpen) {
      menu.close();
      return;
    }
    if (this.widget.waits != null) return;
    hideTextSelectionOverlay(FocusManager.instance.primaryFocus);
    final overlay = Overlay.of(pill).context.findRenderObject()! as RenderBox;
    final box = pill.findRenderObject()! as RenderBox;
    final Offset(dx: left, dy: top) = box.localToGlobal(
      Offset.zero,
      ancestor: overlay,
    );
    final Size(:width, :height) = overlay.size;
    final view = MediaQuery.of(pill);
    final safe = view.padding + EdgeInsets.only(bottom: view.viewInsets.bottom);
    final upward =
        top - safe.top > height - safe.bottom - top - box.size.height;
    final right = Space.s200 + safe.right;
    final room = MediaQuery.textScalerOf(pill).scale(least);
    final start = min(left, max(Space.s200 + safe.left, width - right - room));
    this.setState(() {
      this.shift = start - left;
      // Cut to the room right of its start, the menu stays clear of the
      // screen's right edge, which the layout would push it flush against.
      this.reserved = EdgeInsets.fromLTRB(
        start,
        Space.s200 + safe.top,
        right,
        upward
            ? max(Space.s100, height - top - safe.bottom + Space.s100)
            : Space.s200,
      );
    });
    // Placed at the screen's bottom edge, the menu doesn't fit, so it moves
    // above the pill, where `reserved` keeps it short enough to fit.
    menu.open(position: upward ? Offset(this.shift, height - top) : null);
  }

  @override
  Widget build(BuildContext context) => MediaQuery.fromView(
    view: View.of(context),
    child: Builder(builder: this.buildMenu),
  );

  Widget buildMenu(BuildContext context) {
    final p = LxPalette.of(context);
    final waits = this.widget.waits;
    final unnamed = waits == PickWaits.unnamed;
    final placement = this.widget.placement;
    final phone = placement != PickPlacement.regular;
    final label = unnamed
        ? this.widget.label
        : "${this.widget.label}: ${this.widget.picked}";
    return MenuAnchor(
      controller: this.menu,
      // Otherwise the menu takes its longest name's width, past the screen.
      crossAxisUnconstrained: false,
      // The window's inset changes even while the menu is open.
      reservedPadding: this.reserved.add(
        EdgeInsets.only(
          bottom:
              MediaQuery.paddingOf(context).bottom +
              MediaQuery.viewInsetsOf(context).bottom,
        ),
      ),
      alignmentOffset: Offset(this.shift, Space.s100),
      style: const MenuStyle(
        maximumSize: WidgetStatePropertyAll(Size(352, double.infinity)),
      ),
      menuChildren: [
        if (this.widget.caption case final caption?) ...[
          Padding(
            padding: const EdgeInsets.all(Space.s300),
            child: PickCaption(caption),
          ),
          const Divider(height: Space.s200),
        ],
        ...this.widget.children,
      ],
      builder: (pill, _, _) => Tooltip(
        message: label,
        excludeFromSemantics: true,
        child: TextButton(
          onPressed: this.widget.enabled ? () => this.toggle(pill) : null,
          style: TextButton.styleFrom(
            foregroundColor: p.fgSecondary,
            iconColor: p.fgSecondary,
            disabledForegroundColor: p.fgTertiary,
            disabledIconColor: p.fgTertiary,
            minimumSize: this.widget.touchTarget
                ? const Size.square(kMinInteractiveDimension)
                : Size(0, phone ? 44 : 32),
            visualDensity: this.widget.touchTarget || phone
                ? VisualDensity.standard
                : null,
            tapTargetSize: phone ? MaterialTapTargetSize.shrinkWrap : null,
            alignment: switch (placement) {
              PickPlacement.top => AlignmentDirectional.bottomStart,
              PickPlacement.bottom => AlignmentDirectional.topStart,
              _ => Alignment.center,
            },
            padding: switch (placement) {
              PickPlacement.regular => const EdgeInsets.symmetric(
                horizontal: Space.s200,
              ),
              PickPlacement.compact => EdgeInsets.zero,
              _ => const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
            },
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(LxRadius.r200),
            ),
            textStyle: context.fonts.fontUI.copyWith(
              fontSize: Fonts.size100,
              fontVariations: [context.fonts.weightMedium],
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: this.pillText(
                  label,
                  unnamed: unnamed,
                  placement: placement,
                ),
              ),
              const SizedBox(width: 2),
              if (waits == null)
                const Icon(LxIcons.chevronDown, size: 16)
              else
                // Smaller than the name, so it reads as a separate mark.
                SizedBox.square(
                  dimension: 16,
                  child: Center(
                    child: Spinner(
                      size: 9,
                      color: p.fgSecondary,
                      label: "Loading",
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget pillText(
    String label, {
    required bool unnamed,
    required PickPlacement placement,
  }) {
    final picked = this.widget.picked;
    return Semantics(
      label: label,
      excludeSemantics: true,
      child: Opacity(
        opacity: unnamed ? 0 : 1,
        child: placement == PickPlacement.compact
            ? LayoutBuilder(
                builder: (context, room) => Text(
                  textWidths(context, picked).line <= room.maxWidth
                      ? picked
                      : this.widget.shortLabel ?? this.widget.label,
                ),
              )
            : Text(
                picked,
                maxLines: placement == PickPlacement.inline ? 1 : 2,
                overflow: TextOverflow.ellipsis,
              ),
      ),
    );
  }
}

/// A choice in a [PickMenu], marked while it is the picked one.
class PickRow extends StatelessWidget {
  const PickRow({
    super.key,
    required this.checked,
    required this.onPick,
    required this.child,
    this.touchTarget = false,
  });

  final bool checked;

  /// None if it can't be picked.
  final VoidCallback? onPick;
  final Widget child;
  final bool touchTarget;

  @override
  Widget build(BuildContext context) => MenuItemButton(
    onPressed: this.onPick,
    style: PickMenu.itemStyle(context).copyWith(
      minimumSize: this.touchTarget
          ? const WidgetStatePropertyAll(Size.square(kMinInteractiveDimension))
          : null,
      visualDensity: this.touchTarget ? VisualDensity.standard : null,
    ),
    leadingIcon: Visibility.maintain(
      visible: this.checked,
      child: const Icon(LxIcons.check, size: 18),
    ),
    child: Semantics(
      checked: this.checked,
      inMutuallyExclusiveGroup: true,
      child: this.child,
    ),
  );
}

/// A caption above the choices in a picker.
class PickCaption extends StatelessWidget {
  const PickCaption(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    // Narrower than the menu would grow for it, as wide as about its rows.
    constraints: const BoxConstraints(maxWidth: 280),
    child: Text(
      this.text,
      style: context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).fgSecondary,
        fontSize: Fonts.size100,
        height: 1.4,
      ),
    ),
  );
}
