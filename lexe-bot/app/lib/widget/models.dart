// A model as the pickers list it: its name and lock and, at the row's end,
// quieter, its price against the cheapest model's; the composer's picker; and
// the models' prices, which a picker's "How model prices work" opens, and
// the credit page shows.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show HomeView, ModelPriceView, ModelView, PriceView, PrivacyLevelView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/level.dart' show turnLevel;
import 'package:lexe_bot/models.dart'
    show ModelOptions, hasPrices, modelChoices, modelsCaption, relativePrice;
import 'package:lexe_bot/privacy.dart' show privacyModels;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show WholeWords, fitsWords, isDesktop, openPage;
import 'package:lexe_bot/widget/level.dart' show LevelGlyph;
import 'package:lexe_bot/widget/pick_menu.dart'
    show PickCaption, PickMenu, PickPlacement, PickRow, PickWaits;

/// The item that opens [openModelPrices] from a picker.
const String pricesItem = "How model prices work";

/// A chat's model, picked from the models the client offers.
class ModelPicker extends StatelessWidget {
  const ModelPicker({
    super.key,
    required this.model,
    required this.name,
    required this.options,
    required this.home,
    this.chatLevel,
    this.switching = false,
    this.teeOnly = false,
    this.chooseTee = false,
    this.showRelativePrice = true,
    this.placement = PickPlacement.regular,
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
  final bool switching;
  final bool teeOnly;
  final bool chooseTee;

  /// Shows the relative price badges used in Settings' picker.
  final bool showRelativePrice;

  /// Where this picker goes in the composer.
  final PickPlacement placement;

  final ValueChanged<String> onSelected;

  @override
  Widget build(BuildContext context) {
    final options = this.options;
    final models = this.teeOnly
        ? privacyModels(options.models, locked: true)
        : options.models;
    final available = options.available;
    final listed = modelChoices(models, this.model, available: available?.id);
    final choices = [
      for (final model in listed)
        (
          model: model,
          level: turnLevel(model, this.home, chat: this.chatLevel),
        ),
    ];
    // The caption says nobody else reads the chats, which an open lock
    // contradicts: the chat's own, or a model's.
    final levels = [this.chatLevel, for (final c in choices) c.level];
    final closed = levels.every(
      (level) => (level ?? PrivacyLevelView.tee) == PrivacyLevelView.tee,
    );
    return PickMenu(
      label: "Model",
      placement: this.placement,
      touchTarget: !isDesktop,
      picked: this.chooseTee ? "Choose a TEE model" : this.name,
      caption: closed && !this.chooseTee ? modelsCaption : null,
      enabled: models.isNotEmpty,
      waits: this.switching ? PickWaits.named : null,
      children: [
        if (available != null)
          Padding(
            padding: const EdgeInsets.all(Space.s300),
            child: PickCaption(
              "Choose ${available.name} for this chat only, even if it’s "
              "already checked. Your default stays the same.",
            ),
          ),
        for (final (:model, :level) in choices) this.row(model, level),
        if (hasPrices(models)) ...[
          const Divider(height: Space.s200),
          MenuItemButton(
            onPressed: () => openModelPrices(context, models),
            style: PickMenu.itemStyle(context),
            leadingIcon: const Icon(LxIcons.credits, size: 18),
            child: const Text(pricesItem),
          ),
        ],
      ],
    );
  }

  /// `choice` in the menu, checked if it is the chat's, with the lock of
  /// `level`.
  Widget row(ModelView choice, PrivacyLevelView? level) {
    final enabled = this.options.canPick(choice.id);
    return PickRow(
      key: ValueKey((choice.id, this.options.free)),
      checked: enabled && choice.id == this.model,
      onPick: enabled ? () => this.onSelected(choice.id) : null,
      child: ModelChoice(
        model: choice,
        level: level,
        showRelativePrice: this.showRelativePrice,
      ),
    );
  }
}

/// `model` in a picker: its name and the lock of `level`, if known, then at
/// the row's end its plan requirement or relative price.
class ModelChoice extends StatelessWidget {
  const ModelChoice({
    super.key,
    required this.model,
    this.level,
    this.showRelativePrice = true,
  });

  final ModelView model;
  final PrivacyLevelView? level;

  /// Shows the relative price when the model has no plan requirement.
  final bool showRelativePrice;

  @override
  Widget build(BuildContext context) {
    final name = Text(this.model.name);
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
    final cost =
        this.model.withPlan ??
        (this.showRelativePrice ? relativePrice(this.model) : null);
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
    final small = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text("Models are priced in credits.", style: small),
        const SizedBox(height: Space.s200),
        _Prices(models: this.models),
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

/// The models' prices: in a table, or where a column would split a word or a
/// number, or let its figures run into the next column's, in a list.
class _Prices extends StatelessWidget {
  const _Prices({required this.models});

  final List<ModelView> models;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final base = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      fontFeatures: const [Fonts.featTabularNumbers],
    );
    final muted = base.copyWith(color: p.fgSecondary, fontSize: Fonts.size100);
    final priced = [
      for (final model in this.models)
        if (model.price case final ModelPriceView price)
          (
            name: model.name,
            prices: [
              ("Reads", price.reads),
              ("Recent", price.recent),
              ("Writes", price.writes),
            ],
          ),
    ];
    return LayoutBuilder(
      builder: (context, constraints) =>
          _PriceTable.fits(context, constraints.maxWidth, priced, base, muted)
          ? _PriceTable(priced: priced, base: base, muted: muted)
          : _PriceList(priced: priced, base: base, muted: muted),
    );
  }
}

/// A model's name, and its price for each kind of text, by the kind's name.
typedef _Priced = ({String name, List<(String, PriceView)> prices});

/// A row of `child` over a rule: a model's, read out as a sentence for each
/// of its prices, or without a `model`, the headings', which those repeat.
class _PriceRow extends StatelessWidget {
  const _PriceRow({this.model, required this.child});

  final _Priced? model;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final row = ExcludeSemantics(
      child: DecoratedBox(
        decoration: BoxDecoration(
          border: Border(
            bottom: BorderSide(color: LxPalette.of(context).border),
          ),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.s200),
          child: this.child,
        ),
      ),
    );
    final model = this.model;
    if (model == null) return row;
    return Semantics(
      container: true,
      label: [
        "${model.name}.",
        for (final (kind, price) in model.prices)
          "$kind: ${price.perWords} ${_Units.words}, "
              "${price.perTokens} ${_Units.tokens}.",
      ].join(" "),
      child: row,
    );
  }
}

/// A price per 1,000 words over the same per million tokens.
class _Figures extends StatelessWidget {
  const _Figures(this.price, {required this.base, required this.muted});

  final PriceView price;
  final TextStyle base;
  final TextStyle muted;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.end,
    children: [
      Text(this.price.perWords, style: this.base),
      Text(this.price.perTokens, style: this.muted),
    ],
  );
}

/// A row for each model, its name, and its prices in a column for each kind
/// of text; then the units, under a bracket under the prices.
class _PriceTable extends StatelessWidget {
  const _PriceTable({
    required this.priced,
    required this.base,
    required this.muted,
  });

  final List<_Priced> priced;
  final TextStyle base;
  final TextStyle muted;

  static const _name = 5;
  static const _price = 2;

  /// Whether the table of `priced`, `width` points wide, keeps each word and
  /// number whole, and a gap before each price.
  static bool fits(
    BuildContext context,
    double width,
    List<_Priced> priced,
    TextStyle base,
    TextStyle muted,
  ) {
    final share = width / (_name + 3 * _price);
    final gap = MediaQuery.textScalerOf(context).scale(Space.s200);
    return fitsWords(context, share * _name, [
          ("Model", muted),
          for (final model in priced) (model.name, base),
        ]) &&
        fitsWords(context, share * _price - gap, [
          for (final model in priced)
            for (final (kind, price) in model.prices) ...[
              (kind, muted),
              (price.perWords, base),
              (price.perTokens, muted),
            ],
        ]) &&
        fitsWords(context, share * 3 * _price - _Units.inset, [
          ("${_Units.words}*", muted),
          (_Units.tokens, muted),
        ]);
  }

  @override
  Widget build(BuildContext context) {
    Widget row(Widget name, Iterable<Widget> prices, {_Priced? model}) =>
        _PriceRow(
          model: model,
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.baseline,
            textBaseline: TextBaseline.alphabetic,
            children: [
              Expanded(flex: _name, child: name),
              for (final price in prices)
                Expanded(
                  flex: _price,
                  child: Align(
                    alignment: Alignment.centerRight,
                    heightFactor: 1,
                    child: price,
                  ),
                ),
            ],
          ),
        );

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        row(Text("Model", style: this.muted), [
          for (final kind in ["Reads", "Recent", "Writes"])
            Text(kind, style: this.muted),
        ]),
        for (final model in this.priced)
          row(model: model, Text(model.name, style: this.base), [
            for (final (_, price) in model.prices)
              _Figures(price, base: this.base, muted: this.muted),
          ]),
        const SizedBox(height: Space.s200),
        Row(
          children: [
            const Spacer(flex: _name),
            Expanded(
              flex: 3 * _price,
              child: Padding(
                padding: const EdgeInsets.only(left: _Units.inset),
                child: ExcludeSemantics(child: _Units(style: this.muted)),
              ),
            ),
          ],
        ),
      ],
    );
  }
}

/// Each model's name over a line for each kind of text, the kind's name and
/// its price, under the units in the figures' own styles.
class _PriceList extends StatelessWidget {
  const _PriceList({
    required this.priced,
    required this.base,
    required this.muted,
  });

  final List<_Priced> priced;
  final TextStyle base;
  final TextStyle muted;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      _PriceRow(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            WholeWords(
              "${_Units.words}*",
              style: this.muted.copyWith(color: this.base.color),
              textAlign: TextAlign.end,
            ),
            WholeWords(
              _Units.tokens,
              style: this.muted,
              textAlign: TextAlign.end,
            ),
          ],
        ),
      ),
      for (final model in this.priced)
        _PriceRow(
          model: model,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Space.s100,
            children: [
              WholeWords(
                model.name,
                style: this.base.copyWith(
                  fontVariations: [context.fonts.weightMedium],
                ),
              ),
              for (final (kind, price) in model.prices)
                Row(
                  crossAxisAlignment: CrossAxisAlignment.baseline,
                  textBaseline: TextBaseline.alphabetic,
                  spacing: Space.s200,
                  children: [
                    Expanded(child: WholeWords(kind, style: this.muted)),
                    _Figures(price, base: this.base, muted: this.muted),
                  ],
                ),
            ],
          ),
        ),
    ],
  );
}

/// The prices' units, centered under a bracket, or where it is wide enough,
/// the first between its ends.
class _Units extends StatelessWidget {
  const _Units({required this.style});

  final TextStyle style;

  static const words = "credits per 1,000 words";
  static const tokens = "credits per million tokens";

  /// The room before the bracket, in the table.
  static const double inset = Space.s400;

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
      "$words*",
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
          Text(tokens, style: this.style, textAlign: TextAlign.center),
        ],
      ),
    );
  }
}

/// What each kind of text a model is priced for is, by its name and the
/// developers' word for it: a table, or where a column would split a word,
/// each meaning under its name.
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
    final muted = context.fonts.fontUI.copyWith(color: p.fgSecondary);
    final nameStyle = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      fontVariations: [context.fonts.weightMedium],
    );
    final wordStyle = muted.copyWith(fontSize: Fonts.size100);
    final meaningStyle = muted.copyWith(fontSize: Fonts.size200, height: 1.4);
    Widget term(String name, String word) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(name, style: nameStyle),
        Text(word, style: wordStyle),
      ],
    );

    const share = 0.4;
    final table = Table(
      // As wide as the widest term, up to a share past which it wraps.
      columnWidths: const {
        0: MinColumnWidth(IntrinsicColumnWidth(), FractionColumnWidth(share)),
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
                child: term(name, word),
              ),
              Padding(
                padding: EdgeInsets.only(top: i == 0 ? 0 : Space.s300),
                child: Text(meaning, style: meaningStyle),
              ),
            ],
          ),
      ],
    );
    return LayoutBuilder(
      builder: (context, room) {
        final width = room.maxWidth;
        final names = fitsWords(context, width * share - Space.s400, [
          for (final (name, word, _) in terms) ...[
            (name, nameStyle),
            (word, wordStyle),
          ],
        ]);
        final meanings = fitsWords(context, width * (1 - share), [
          for (final (_, _, meaning) in terms) (meaning, meaningStyle),
        ]);
        if (names && meanings) return table;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Space.s300,
          children: [
            for (final (name, word, meaning) in terms)
              Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  term(name, word),
                  Text(meaning, style: meaningStyle),
                ],
              ),
          ],
        );
      },
    );
  }
}
