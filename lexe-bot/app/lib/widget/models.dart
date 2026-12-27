// A model as the pickers list it: its name and lock and, at the row's end,
// quieter, its price against the cheapest model's; the caption over the
// list; the composer's picker; and the models' prices, which a picker's "How
// model prices work" opens, and the credit page shows.

import 'dart:math' show max;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show HomeView, ModelView, PriceView, PrivacyLevelView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/level.dart' show turnLevel;
import 'package:lexe_bot/models.dart'
    show ModelOptions, hasPrices, modelChoices, modelsCaption, relativePrice;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart' show openPage;
import 'package:lexe_bot/widget/level.dart' show LevelGlyph;

/// The item that opens [openModelPrices] from a picker.
const String pricesItem = "How model prices work";

/// A chat's model, from the models the client offers: a quiet pill naming
/// it, whose menu changes it. The menu opens upward, so neither the screen's
/// edge nor the keyboard under the composer covers it, and a long one
/// scrolls.
class ModelPicker extends StatefulWidget {
  const ModelPicker({
    super.key,
    required this.model,
    required this.name,
    required this.options,
    required this.home,
    this.chatLevel,
    required this.onSelected,
  });

  /// The model's id, which the menu checks; none while the client offers
  /// none.
  final String? model;

  /// The model's name for the user.
  final String name;
  final ModelOptions options;

  /// The home the chat runs on, whose way to each model its lock counts;
  /// none while the client doesn't know it, which shows no locks.
  final HomeView? home;

  /// The level of the chat the picker is for, if it has one; a model's lock
  /// is no more private.
  final PrivacyLevelView? chatLevel;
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
    final options = this.widget.options;
    final models = options.models;
    final available = options.available;
    final listed = modelChoices(
      models,
      this.widget.model,
      available: available?.id,
    );
    final choices = [
      for (final model in listed)
        (
          model: model,
          level: turnLevel(
            model,
            this.widget.home,
            chat: this.widget.chatLevel,
          ),
        ),
    ];
    // The caption says nobody else reads the chats, which an open lock
    // contradicts: the chat's own, or a model's.
    final levels = [this.widget.chatLevel, for (final c in choices) c.level];
    final closed = levels.every(
      (level) => (level ?? PrivacyLevelView.tee) == PrivacyLevelView.tee,
    );
    return MenuAnchor(
      // Otherwise the menu takes its longest name's width, past the screen.
      crossAxisUnconstrained: false,
      reservedPadding: this.reserved,
      alignmentOffset: const Offset(0, Space.s100),
      style: const MenuStyle(
        maximumSize: WidgetStatePropertyAll(Size(352, double.infinity)),
      ),
      menuChildren: [
        if (closed) ...const [
          Padding(padding: EdgeInsets.all(Space.s300), child: ModelsCaption()),
          Divider(height: Space.s200),
        ],
        if (available != null)
          Padding(
            padding: const EdgeInsets.all(Space.s300),
            child: ModelsCaption(
              text:
                  "Choose ${available.name} for this chat only, even if it’s "
                  "already checked. Your default stays the same.",
            ),
          ),
        for (final (:model, :level) in choices)
          this.item(context, model, level),
        if (hasPrices(models)) ...[
          const Divider(height: Space.s200),
          MenuItemButton(
            onPressed: () => openModelPrices(context, models),
            style: this.itemStyle(context),
            leadingIcon: const Icon(LxIcons.credits, size: 18),
            child: const Text(pricesItem),
          ),
        ],
      ],
      builder: (pill, menu, _) => Tooltip(
        message: label,
        excludeFromSemantics: true,
        child: TextButton(
          onPressed: models.isEmpty ? null : () => this.toggle(pill, menu),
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

  /// The menu's items' style.
  ButtonStyle itemStyle(BuildContext context) {
    final p = LxPalette.of(context);
    return MenuItemButton.styleFrom(
      foregroundColor: p.foreground,
      iconColor: p.foreground,
      textStyle: Fonts.fontUI.copyWith(fontSize: Fonts.size200),
    );
  }

  /// `choice` in the menu, checked if it is the chat's, with the lock of
  /// `level`.
  Widget item(BuildContext context, ModelView choice, PrivacyLevelView? level) {
    final enabled = this.widget.options.canPick(choice.id);
    final checked = enabled && choice.id == this.widget.model;
    final select = this.widget.onSelected;
    return MenuItemButton(
      key: ValueKey((choice.id, this.widget.options.free)),
      onPressed: enabled ? () => select(choice.id) : null,
      style: this.itemStyle(context),
      leadingIcon: Visibility.maintain(
        visible: checked,
        child: const Icon(LxIcons.check, size: 18),
      ),
      child: Semantics(
        checked: checked,
        inMutuallyExclusiveGroup: true,
        child: ModelChoice(model: choice, level: level),
      ),
    );
  }
}

/// `model` in a picker: its name and the lock of `level`, if known, then at
/// the row's end its plan requirement or relative price.
class ModelChoice extends StatelessWidget {
  const ModelChoice({super.key, required this.model, this.level});

  final ModelView model;
  final PrivacyLevelView? level;

  @override
  Widget build(BuildContext context) {
    final name = Text(this.model.name, overflow: TextOverflow.ellipsis);
    final level = this.level;
    final text = level == null
        ? name
        : Row(
            mainAxisSize: MainAxisSize.min,
            spacing: Space.s100,
            children: [
              Flexible(child: name),
              LevelGlyph(level: level),
            ],
          );
    final cost = this.model.withPlan ?? relativePrice(this.model);
    if (cost == null) return text;
    // Where the row has no room for both, as with a long name or at a large
    // text size, the price goes under the name.
    return Wrap(
      alignment: WrapAlignment.spaceBetween,
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: Space.s400,
      children: [
        text,
        Text(
          cost,
          style: TextStyle(
            color: LxPalette.of(context).fgSecondary,
            fontSize: Fonts.size100,
            fontFeatures: const [Fonts.featTabularNumbers],
          ),
        ),
      ],
    );
  }
}

/// A caption above the models in a picker.
class ModelsCaption extends StatelessWidget {
  const ModelsCaption({super.key, this.text = modelsCaption});

  final String text;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    // Narrower than the menu would grow for it, as wide as about its rows.
    constraints: const BoxConstraints(maxWidth: 280),
    child: Text(
      this.text,
      style: Fonts.fontUI.copyWith(
        color: LxPalette.of(context).fgSecondary,
        fontSize: Fonts.size100,
        height: 1.4,
      ),
    ),
  );
}

/// Opens [ModelPrices] of `models`: a page on a phone, a dialog on a wide
/// screen.
Future<void> openModelPrices(BuildContext context, List<ModelView> models) =>
    openPage(
      context,
      (inDialog) => _ModelPricesPage(models: models, inDialog: inDialog),
    );

class _ModelPricesPage extends StatelessWidget {
  const _ModelPricesPage({required this.models, required this.inDialog});

  final List<ModelView> models;

  /// Shown in a dialog, which closes, rather than a page, which goes back.
  final bool inDialog;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final background = this.inDialog ? p.surface : p.background;
    return Scaffold(
      backgroundColor: background,
      appBar: AppBar(
        backgroundColor: background,
        title: const Text("Model prices"),
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: "Close",
          onPressed: () => Navigator.of(context).pop(),
          icon: Icon(this.inDialog ? LxIcons.close : LxIcons.back),
        ),
      ),
      body: ListView(
        padding: const EdgeInsets.fromLTRB(
          Space.s400,
          Space.s200,
          Space.s400,
          Space.s600,
        ),
        children: [ModelPrices(models: this.models)],
      ),
    );
  }
}

/// What each of `models` that has a price costs, in credits per 1,000 words
/// and per million tokens, for the text it reads, the text it read recently
/// and the text it writes, and what those mean, under a title of its page's
/// or section's.
class ModelPrices extends StatelessWidget {
  const ModelPrices({super.key, required this.models});

  final List<ModelView> models;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final small = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text("Models are priced in credits.", style: small),
        const SizedBox(height: Space.s200),
        _PriceTable(models: this.models),
        const SizedBox(height: Space.s400),
        const _Terms(),
        const SizedBox(height: Space.s400),
        Text(
          "* Models charge by the token, not by the word. 1,000 words are "
          "about 1,400 tokens.",
          style: small.copyWith(fontSize: Fonts.size100),
        ),
      ],
    );
  }
}

/// The models' prices as a table: a row for each, its name, and for its
/// reads, recent text and writes, a price per 1,000 words over its price
/// per million tokens; then the units, under a bracket under the prices.
/// Too narrow for its text's size, it scrolls sideways.
class _PriceTable extends StatelessWidget {
  const _PriceTable({required this.models});

  final List<ModelView> models;

  /// The least width the columns fit in, at the default text size.
  static const double least = 240;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final base = Fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      fontFeatures: const [Fonts.featTabularNumbers],
    );
    final muted = base.copyWith(color: p.fgSecondary, fontSize: Fonts.size100);

    Widget price(PriceView price) => Column(
      crossAxisAlignment: CrossAxisAlignment.end,
      children: [
        Text(price.perWords, style: base),
        Text(price.perTokens, style: muted),
      ],
    );

    /// A row of `name` and the three prices, over a rule.
    Widget row(Widget name, List<Widget> prices) => DecoratedBox(
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: p.border)),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: Space.s200),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.baseline,
          textBaseline: TextBaseline.alphabetic,
          children: [
            Expanded(flex: 5, child: name),
            for (final price in prices)
              Expanded(
                flex: 2,
                child: Align(
                  alignment: Alignment.centerRight,
                  heightFactor: 1,
                  child: price,
                ),
              ),
          ],
        ),
      ),
    );

    final table = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        row(Text("Model", style: muted), [
          for (final head in ["Reads", "Recent", "Writes"])
            Text(head, style: muted),
        ]),
        for (final model in this.models)
          if (model.price case final prices?)
            row(Text(model.name, style: base), [
              price(prices.reads),
              price(prices.recent),
              price(prices.writes),
            ]),
        const SizedBox(height: Space.s200),
        Row(
          children: [
            const Spacer(flex: 5),
            Expanded(
              flex: 6,
              child: Padding(
                padding: const EdgeInsets.only(left: Space.s400),
                child: _Units(style: muted),
              ),
            ),
          ],
        ),
      ],
    );
    final scale = MediaQuery.textScalerOf(context).scale;
    return LayoutBuilder(
      builder: (context, constraints) => SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: SizedBox(
          width: max(constraints.maxWidth, scale(least)),
          child: table,
        ),
      ),
    );
  }
}

/// The prices' units, centered under a bracket, or where it is wide enough,
/// the first between its ends.
class _Units extends StatelessWidget {
  const _Units({required this.style});

  final TextStyle style;

  /// The width the units fit between the ends in, at the default text size.
  static const double between = 320;

  @override
  Widget build(BuildContext context) {
    final scale = MediaQuery.textScalerOf(context).scale;
    final line = BorderSide(color: this.style.color!);
    // The ends come down to the middle of the units' line.
    Widget bracket({bool left = true, bool right = true}) => Container(
      height: 0.6 * scale(this.style.fontSize!),
      decoration: BoxDecoration(
        border: Border(
          left: left ? line : BorderSide.none,
          right: right ? line : BorderSide.none,
          bottom: line,
        ),
      ),
    );
    final units = Text(
      "credits per 1,000 words*",
      style: this.style.copyWith(color: LxPalette.of(context).foreground),
      textAlign: TextAlign.center,
    );
    return LayoutBuilder(
      builder: (context, constraints) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (constraints.maxWidth >= scale(between))
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: Space.s200,
              children: [
                Expanded(child: bracket(right: false)),
                units,
                Expanded(child: bracket(left: false)),
              ],
            )
          else ...[
            bracket(),
            const SizedBox(height: Space.s100),
            units,
          ],
          Text(
            "credits per million tokens",
            style: this.style,
            textAlign: TextAlign.center,
          ),
        ],
      ),
    );
  }
}

/// What each kind of text a model is priced for is, by its name and the
/// developers' word for it.
class _Terms extends StatelessWidget {
  const _Terms();

  static const terms = [
    (
      "Reads",
      "(input)",
      "Reads is text that the model sees for the first time, such as your "
          "message, a file or a web page.",
    ),
    // Tinfoil keeps a chat cached for no fixed time: one not used again
    // typically goes within minutes, and at the tail within hours.
    // https://docs.tinfoil.sh/sdk/prompt-caching
    (
      "Recent",
      "(cached input)",
      "Recent is chat history that the model sees again. A model doesn't "
          "have a memory, so the whole chat is sent again each time the "
          "model replies or uses a tool. After a break of a few minutes to a "
          "few hours, the chat no longer counts as Recent, so you pay the "
          "Reads price for the chat once, at the next reply.",
    ),
    (
      "Writes",
      "(output)",
      "Writes is the model's reply, and the model's thinking before the "
          "reply.",
    ),
  ];

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final muted = Fonts.fontUI.copyWith(color: p.fgSecondary);
    return Table(
      // As wide as the widest term, up to a share past which it wraps.
      columnWidths: const {
        0: MinColumnWidth(IntrinsicColumnWidth(), FractionColumnWidth(0.4)),
      },
      children: [
        for (final (i, (name, word, meaning)) in terms.indexed)
          TableRow(
            children: [
              Padding(
                padding: EdgeInsets.only(
                  top: i == 0 ? 0 : Space.s300,
                  right: Space.s400,
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      name,
                      style: Fonts.fontUI.copyWith(
                        color: p.foreground,
                        fontSize: Fonts.size200,
                        fontVariations: [Fonts.weightMedium],
                      ),
                    ),
                    Text(word, style: muted.copyWith(fontSize: Fonts.size100)),
                  ],
                ),
              ),
              Padding(
                padding: EdgeInsets.only(top: i == 0 ? 0 : Space.s300),
                child: Text(
                  meaning,
                  style: muted.copyWith(fontSize: Fonts.size200, height: 1.4),
                ),
              ),
            ],
          ),
      ],
    );
  }
}
