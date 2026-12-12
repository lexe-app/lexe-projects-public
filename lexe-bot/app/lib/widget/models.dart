// A model as the pickers list it: its name and, after it, quieter, its cost
// against the cheapest model's, and under them its price; the captions over
// the list; and the composer's picker.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show ModelView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/models.dart'
    show captions, costMultiplier, modelSpoken;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;

/// A chat's model, from the models the client offers: a quiet pill naming
/// it, whose menu changes it. The menu opens upward, so neither the screen's
/// edge nor the keyboard under the composer covers it, and a long one
/// scrolls.
class ModelPicker extends StatefulWidget {
  const ModelPicker({
    super.key,
    required this.model,
    required this.name,
    required this.models,
    required this.onSelected,
  });

  /// The model's id, which the menu checks; none while the client offers
  /// none.
  final String? model;

  /// The model's name for the user.
  final String name;
  final List<ModelView> models;
  final ValueChanged<String> onSelected;

  @override
  State<ModelPicker> createState() => _ModelPickerState();
}

class _ModelPickerState extends State<ModelPicker> {
  /// The room the menu leaves free, which bounds its size: all left of the
  /// pill, where it starts, the screen's safe edges, the keyboard and, when
  /// it opens upward, everything from just above the pill down.
  EdgeInsets reserved = const EdgeInsets.all(Space.s200);

  /// Opens the menu from `pill`, upward if there is more room above it than
  /// below, or closes it.
  void toggle(BuildContext pill, MenuController menu) {
    if (menu.isOpen) {
      menu.close();
      return;
    }
    // A selection's context menu stays open past a click outside it, so it
    // closes here rather than show under this menu.
    ContextMenuController.removeAny();
    final overlay = Overlay.of(pill).context.findRenderObject()! as RenderBox;
    final box = pill.findRenderObject()! as RenderBox;
    final Offset(dx: left, dy: top) = box.localToGlobal(
      Offset.zero,
      ancestor: overlay,
    );
    final height = overlay.size.height;
    // The scaffold takes the keyboard's inset out of its body's, so the
    // window says where the keyboard is.
    final view = MediaQueryData.fromView(View.of(pill));
    final safe = view.padding + EdgeInsets.only(bottom: view.viewInsets.bottom);
    final upward =
        top - safe.top > height - safe.bottom - top - box.size.height;
    this.setState(() {
      // Cut to the room right of the pill, the menu stays clear of the
      // screen's right edge, which the layout would push it flush against.
      this.reserved = EdgeInsets.fromLTRB(
        left,
        Space.s200 + safe.top,
        Space.s200 + safe.right,
        upward ? height - top + Space.s100 : Space.s200 + safe.bottom,
      );
    });
    // Placed at the screen's bottom edge, the menu doesn't fit, so it moves
    // above the pill, where `reserved` keeps it short enough to fit.
    menu.open(position: upward ? Offset(0, height - top) : null);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final label = "Model: ${this.widget.name}";
    final lines = captions(this.widget.models);
    return MenuAnchor(
      // Otherwise the menu takes its longest name's width, past the screen.
      crossAxisUnconstrained: false,
      reservedPadding: this.reserved,
      alignmentOffset: const Offset(0, Space.s100),
      style: const MenuStyle(
        maximumSize: WidgetStatePropertyAll(Size(352, double.infinity)),
      ),
      menuChildren: [
        if (lines.isNotEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.s300,
              Space.s200,
              Space.s300,
              Space.s100,
            ),
            child: ModelsCaption(lines: lines),
          ),
        for (final choice in this.widget.models) this.item(context, choice),
      ],
      builder: (pill, menu, _) => Tooltip(
        message: label,
        excludeFromSemantics: true,
        child: TextButton(
          onPressed: this.widget.models.isEmpty
              ? null
              : () => this.toggle(pill, menu),
          style: TextButton.styleFrom(
            foregroundColor: p.fgSecondary,
            iconColor: p.fgSecondary,
            disabledForegroundColor: p.fgTertiary,
            disabledIconColor: p.fgTertiary,
            minimumSize: const Size(0, 32),
            padding: const EdgeInsets.symmetric(horizontal: Space.s200),
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(LxRadius.r200),
            ),
            textStyle: Fonts.fontUI.copyWith(
              fontSize: Fonts.size100,
              fontVariations: [Fonts.weightMedium],
            ),
          ),
          child: Semantics(
            label: label,
            excludeSemantics: true,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: Text(
                    this.widget.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                const SizedBox(width: 2),
                const Icon(LxIcons.chevronDown, size: 16),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// `choice` in the menu, checked if it is the chat's.
  Widget item(BuildContext context, ModelView choice) {
    final p = LxPalette.of(context);
    final checked = choice.id == this.widget.model;
    return MenuItemButton(
      onPressed: () => this.widget.onSelected(choice.id),
      style: MenuItemButton.styleFrom(
        foregroundColor: p.foreground,
        iconColor: p.foreground,
        textStyle: Fonts.fontUI.copyWith(fontSize: Fonts.size200),
      ),
      leadingIcon: Visibility.maintain(
        visible: checked,
        child: const Icon(LxIcons.check, size: 18),
      ),
      child: Semantics(
        checked: checked,
        inMutuallyExclusiveGroup: true,
        child: ModelChoice(model: choice),
      ),
    );
  }
}

/// `model` in a picker: its name, or `name` in its place, then its cost if
/// it has one, and under them its price if it has one. A long name is cut
/// short, so the cost keeps to its row.
class ModelChoice extends StatelessWidget {
  const ModelChoice({super.key, required this.model, this.name});

  final ModelView model;
  final String? name;

  @override
  Widget build(BuildContext context) {
    final name = this.name ?? this.model.name;
    final text = Text(name, overflow: TextOverflow.ellipsis);
    final cost = this.model.relativeCost;
    final price = this.model.price;
    if (cost == null && price == null) return text;

    final secondary = TextStyle(color: LxPalette.of(context).fgSecondary);
    final row = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Flexible(child: text),
        if (cost != null) ...[
          const SizedBox(width: Space.s200),
          Text(costMultiplier(cost), style: secondary),
        ],
      ],
    );
    return Semantics(
      label: modelSpoken(name, cost, price),
      excludeSemantics: true,
      child: price == null
          ? row
          : Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                row,
                Text(price, style: secondary.copyWith(fontSize: Fonts.size100)),
              ],
            ),
    );
  }
}

/// [captions]' `lines`, as a picker shows them over its models.
class ModelsCaption extends StatelessWidget {
  const ModelsCaption({super.key, required this.lines});

  final List<String> lines;

  @override
  Widget build(BuildContext context) {
    final style = Fonts.fontUI.copyWith(
      color: LxPalette.of(context).fgSecondary,
      fontSize: Fonts.size100,
    );
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [for (final line in this.lines) Text(line, style: style)],
    );
  }
}
