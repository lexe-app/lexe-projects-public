// The desktop layout of Settings: a navbar of its sections, and beside it the
// page of the chosen one, a card for each of its subsections.

import 'dart:async' show unawaited;

import 'package:flutter/cupertino.dart'
    show CupertinoScrollBehavior, CupertinoScrollbar;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderAbstractViewport;
import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;
import 'package:flutter/semantics.dart' show FocusSemanticEvent, OrdinalSortKey;
import 'package:lexe_bot/sections.dart' show Pin, inView, keepPin;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show Description, InCard, cardPadding, cardTitleStyle;

/// How wide the two panes are.
const double panesWidth = 960;

const double _navbarWidth = 232;

/// What the navbar's text has beside its own style.
const TextStyle _navbarType = TextStyle(letterSpacing: 0);

const BorderRadius _cardCorners = BorderRadius.all(Radius.circular(16));
const BorderRadius _tileCorners = BorderRadius.all(Radius.circular(10));

/// How long the navbar's lists of subsections take to slide, and how. The
/// curve is the same both ways, so that a list that turns back doesn't jump.
const Duration _slideTime = Duration(milliseconds: 200);
const Curve _slideCurve = Curves.easeInOut;

/// How far down the page's pane a title is that the page has scrolled to:
/// level with the navbar's "Settings".
const double _titleTop = 30;

/// How a subsection stands on its section's page.
enum CardStyle {
  /// A card with the title over what it holds.
  titled,

  /// A card with what it holds at the right of the title, on its line.
  beside,

  /// A card that what it holds fills to the edges, with a [CardTitle] of its
  /// own if the subsection has a title.
  filled,

  /// Under the subsection before, in the same card.
  joined,
}

/// A subsection of a section: a setting, or several, under a title.
@immutable
class Subsection {
  const Subsection({
    required this.id,
    required this.title,
    required this.child,
    this.style = CardStyle.titled,
    this.headed = true,
  });

  /// Its own among the subsections of every section.
  final String id;

  /// Its title, by which the navbar lists it, or null for one that the
  /// navbar leaves out.
  final String? title;

  final Widget child;
  final CardStyle style;

  /// Whether the narrow layout writes the title over `child`.
  final bool headed;
}

/// A section of Settings.
@immutable
class Section {
  const Section({
    required this.name,
    required this.icon,
    this.intro,
    required this.subsections,
    this.foot,
  });

  final String name;
  final IconData icon;

  /// What the page says of the section, under its name.
  final String? intro;

  final List<Subsection> subsections;

  /// A button under the last subsection.
  final Widget? foot;

  /// The subsections that the navbar lists.
  List<Subsection> get listed => [
    for (final part in this.subsections)
      if (part.title != null) part,
  ];
}

/// The navbar, with `sections` and the subsections of the one at `chosen`,
/// and the page of that section. The other sections' pages stay, unseen, so
/// that a visit to one loses nothing that the user typed in another.
// TODO(ai): Remove once the app shows the Settings overview.
class SectionPanes extends StatefulWidget {
  const SectionPanes({
    super.key,
    required this.sections,
    required this.chosen,
    required this.onChoose,
    required this.hold,
    this.target,
    required this.version,
  });

  final List<Section> sections;
  final int chosen;
  final ValueChanged<int> onChoose;

  /// Builds what a subsection holds.
  final Widget Function(Subsection part) hold;

  /// The subsection that the page goes to once it is there.
  final String? target;

  /// The navbar's foot.
  final Widget version;

  @override
  State<SectionPanes> createState() => _SectionPanesState();
}

class _SectionPanesState extends State<SectionPanes> {
  final ScrollController page = ScrollController();

  /// The navbar's sections.
  late final List<FocusNode> rows = [
    for (final _ in this.widget.sections) FocusNode(),
  ];

  /// Where each subsection is, by its id.
  final Map<String, _Place> places = {};

  /// The subsection that the navbar marks: none while the page has no room
  /// to scroll.
  final ValueNotifier<String?> seen = ValueNotifier(null);

  /// The subsection the user went to, while it stays marked.
  Pin? pin;

  /// How many times the page went to a subsection.
  int trips = 0;

  late String? target = this.widget.target;

  /// The chosen section's subsections that the navbar lists.
  List<Subsection> get listed =>
      this.widget.sections[this.widget.chosen].listed;

  @override
  void initState() {
    super.initState();
    this.page.addListener(this.mark);
    this.markSoon();
  }

  @override
  void didUpdateWidget(SectionPanes old) {
    super.didUpdateWidget(old);
    if (old.chosen != this.widget.chosen) this.pin = null;
    this.markSoon();
  }

  @override
  void dispose() {
    this.page.dispose();
    for (final row in this.rows) {
      row.dispose();
    }
    for (final place in this.places.values) {
      place.focus.dispose();
    }
    this.seen.dispose();
    super.dispose();
  }

  _Place placeOf(String id) => this.places.putIfAbsent(id, _Place.new);

  /// Marks the subsection in view once the page is laid out, and goes to the
  /// target once it is there.
  void markSoon() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!this.mounted) return;
    this.mark();
    final target = this.target;
    if (target != null && this.listed.any((part) => part.id == target)) {
      this.target = null;
      unawaited(this.go(target));
    }
  });

  /// Marks the subsection in view, or the one the user went to.
  void mark() {
    // The navbar can't change while a frame is laid out.
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      return this.markSoon();
    }
    if (!this.page.hasClients) return;
    final position = this.page.position;
    final room = position.maxScrollExtent;
    final ids = [for (final part in this.listed) part.id];
    // While a page is on its way in, its places aren't there yet.
    if (ids.any((id) => this.placeOf(id).top == null)) return;
    if (room <= 1 || ids.isEmpty) {
      this.pin = null;
      this.seen.value = null;
      return;
    }

    // Not past the page's ends, where a scroll may bounce.
    final scrolled = position.pixels.clamp(0.0, room);
    final height = position.viewportDimension;
    final at = inView(
      [for (final id in ids) this.placeOf(id).top! - scrolled],
      (scrolled: scrolled, height: height, content: room + height),
    );
    if (this.pin case final pin?) {
      this.pin = ids.contains(pin.id)
          ? keepPin(pin, scrolled: scrolled, seen: at, ids: ids)
          : null;
    }
    this.seen.value = this.pin?.id ?? ids[at];
  }

  /// Shows the page of the section at `index`, from its top.
  void choose(int index) {
    // The focus may have been in the page that goes.
    this.rows[index].requestFocus();
    this.trips++;
    this.pin = null;
    // The list that slides away keeps its mark.
    final seen = this.seen.value;
    this.page.jumpTo(0);
    this.seen.value = seen;
    this.widget.onChoose(index);
  }

  /// Scrolls the page until the subsection `id` is at its top, or as far as
  /// the page goes, smoothly unless the device asks for less motion, and
  /// moves the focus to its title. It stays marked until the user scrolls.
  Future<void> go(String id) async {
    final place = this.placeOf(id);
    final position = this.page.position;
    final heading = place.heading;
    if (heading == null) return;
    place.focus.requestFocus();

    final trip = ++this.trips;
    // The first goes with the section's name over it.
    final top = id == this.listed.first.id ? 0.0 : heading - _titleTop;
    final scrolled = top.clamp(0.0, position.maxScrollExtent);
    this.pin = (
      id: id,
      scrolled: scrolled,
      nearest: double.infinity,
      rest: null,
    );
    this.mark();
    if (MediaQuery.disableAnimationsOf(this.context)) {
      this.page.jumpTo(scrolled);
    } else {
      await this.page.animateTo(
        scrolled,
        duration: const Duration(milliseconds: 300),
        curve: Curves.easeOutCubic,
      );
    }
    if (!this.mounted || trip != this.trips) return;
    // The user stopped it short of its place.
    if (this.pin?.rest == null) this.pin = null;
    this.mark();

    // Once a frame has shown it there, where a screen reader can focus it.
    await WidgetsBinding.instance.endOfFrame;
    if (!this.mounted) return;
    place.title.currentContext?.findRenderObject()?.sendSemanticsEvent(
      const FocusSemanticEvent(),
    );
  }

  @override
  Widget build(BuildContext context) => Actions(
    // Escape closes Settings wherever the focus is in it: the page's scaffold
    // would keep it for a drawer.
    actions: {
      DismissIntent: CallbackAction<DismissIntent>(
        onInvoke: (_) => Navigator.maybePop(context),
      ),
    },
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // Each pane's own order, for Tab and a screen reader.
        Semantics(
          sortKey: const OrdinalSortKey(0),
          container: true,
          explicitChildNodes: true,
          child: FocusTraversalGroup(
            child: _Navbar(
              sections: this.widget.sections,
              chosen: this.widget.chosen,
              rows: this.rows,
              seen: this.seen,
              onChoose: this.choose,
              onGo: (id) => unawaited(this.go(id)),
              version: this.widget.version,
            ),
          ),
        ),
        Expanded(
          child: Semantics(
            sortKey: const OrdinalSortKey(1),
            container: true,
            explicitChildNodes: true,
            child: FocusTraversalGroup(
              // The window's height, or a card that comes or goes, changes what
              // is in view, and whether the page scrolls at all.
              child: NotificationListener<ScrollMetricsNotification>(
                onNotification: (_) {
                  this.markSoon();
                  return false;
                },
                child: this.pages(),
              ),
            ),
          ),
        ),
      ],
    ),
  );

  Widget pages() => PrimaryScrollController(
    controller: this.page,
    child: ScrollConfiguration(
      behavior: const _PageScrollBehavior(),
      // The narrow layout's kind, as each subsection moves between the two.
      child: CustomScrollView(
        primary: true,
        slivers: [
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(68, 29, 68, Space.s600),
            sliver: SliverToBoxAdapter(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (final (i, section) in this.widget.sections.indexed)
                    Visibility(
                      visible: i == this.widget.chosen,
                      maintainState: true,
                      child: _SectionPage(
                        section: section,
                        placeOf: this.placeOf,
                        hold: this.widget.hold,
                      ),
                    ),
                ],
              ),
            ),
          ),
        ],
      ),
    ),
  );
}

/// Keeps the page's scrollbar clear of the dialog's round corners.
class _PageScrollBehavior extends CupertinoScrollBehavior {
  const _PageScrollBehavior();

  @override
  Widget buildScrollbar(
    BuildContext context,
    Widget child,
    ScrollableDetails details,
  ) => switch (super.buildScrollbar(context, child, details)) {
    CupertinoScrollbar(:final controller) => CupertinoScrollbar(
      controller: controller,
      mainAxisMargin: 18,
      child: child,
    ),
    final other => other,
  };
}

/// Where a subsection is on the page.
class _Place {
  /// Its card, or what it adds to the card before.
  final GlobalKey card = GlobalKey();
  final GlobalKey title = GlobalKey();

  /// Out of Tab's order: Tab goes on from here once the page goes here.
  final FocusNode focus = FocusNode(skipTraversal: true);

  /// How far down the page its card's top is, or its title's in a card it
  /// isn't first in. Null while it isn't laid out.
  double? get top => _offset(this.card) ?? _offset(this.title);

  /// How far down the page its title is.
  double? get heading => switch (_offset(this.card)) {
    final top? => top + cardPadding,
    null => _offset(this.title),
  };

  static double? _offset(GlobalKey key) {
    final box = key.currentContext?.findRenderObject();
    if (box is! RenderBox || !box.hasSize) return null;
    return RenderAbstractViewport.maybeOf(
      box,
    )?.getOffsetToReveal(box, 0).offset;
  }
}

/// Tells the [CardTitle] under it where its subsection is.
class _PlaceScope extends InheritedWidget {
  const _PlaceScope({super.key, required this.place, required super.child});

  final _Place place;

  @override
  bool updateShouldNotify(_PlaceScope old) => old.place != this.place;
}

/// Around a card's title: what the page goes to, and focuses.
class CardTitle extends StatelessWidget {
  const CardTitle({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final place = context
        .dependOnInheritedWidgetOfExactType<_PlaceScope>()!
        .place;
    return Semantics(
      key: place.title,
      // A node of its own, which a screen reader can be sent to.
      container: true,
      header: true,
      child: Focus(
        focusNode: place.focus,
        includeSemantics: false,
        child: this.child,
      ),
    );
  }
}

/// A section's page: its name, its cards, and the button under them.
class _SectionPage extends StatelessWidget {
  const _SectionPage({
    required this.section,
    required this.placeOf,
    required this.hold,
  });

  final Section section;
  final _Place Function(String id) placeOf;
  final Widget Function(Subsection part) hold;

  @override
  Widget build(BuildContext context) {
    final section = this.section;
    // Each card's subsections.
    final cards = <List<Subsection>>[];
    for (final part in section.subsections) {
      if (part.style == CardStyle.joined) {
        cards.last.add(part);
      } else {
        cards.add([part]);
      }
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: cardPadding),
          child: Semantics(
            header: true,
            child: Text(
              section.name,
              style: Fonts.fontUI.copyWith(
                color: LxPalette.of(context).foreground,
                fontSize: Fonts.size400,
                fontVariations: [Fonts.weightSemiBold],
                letterSpacing: -0.27,
              ),
            ),
          ),
        ),
        if (section.intro case final intro?)
          Padding(
            padding: const EdgeInsets.fromLTRB(
              cardPadding,
              Space.s100,
              cardPadding,
              0,
            ),
            child: InCard(child: Description(intro, intro: true)),
          ),
        for (final card in cards)
          Padding(
            key: ValueKey(card.first.id),
            padding: const EdgeInsets.only(top: Space.s300),
            child: _Card(parts: card, placeOf: this.placeOf, hold: this.hold),
          ),
        if (section.foot case final foot?)
          Padding(
            padding: const EdgeInsets.only(top: Space.s500),
            child: Align(alignment: Alignment.centerLeft, child: foot),
          ),
      ],
    );
  }
}

class _Card extends StatelessWidget {
  const _Card({required this.parts, required this.placeOf, required this.hold});

  /// The card's subsections: the first, and those joined to it.
  final List<Subsection> parts;
  final _Place Function(String id) placeOf;
  final Widget Function(Subsection part) hold;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final first = this.parts.first;
    final style = first.style;
    return Material(
      key: this.placeOf(first.id).card,
      color: p.surface,
      clipBehavior: Clip.antiAlias,
      shape: RoundedRectangleBorder(
        borderRadius: _cardCorners,
        side: BorderSide(color: p.border),
      ),
      child: InCard(
        child: Padding(
          padding: switch (style) {
            CardStyle.filled => EdgeInsets.zero,
            // Its button is taller than its line, and has room around its
            // icon.
            CardStyle.beside => const EdgeInsets.fromLTRB(
              cardPadding,
              cardPadding - 6,
              cardPadding - 9,
              cardPadding - 6,
            ),
            _ => const EdgeInsets.all(cardPadding),
          },
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Space.s300,
            children: [
              for (final part in this.parts)
                _PlaceScope(
                  key: ValueKey(part.id),
                  place: this.placeOf(part.id),
                  child: this.part(context, part),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget part(BuildContext context, Subsection part) {
    final title = CardTitle(
      child: Text(part.title ?? "", style: cardTitleStyle(context)),
    );
    final held = this.hold(part);
    return switch (part.style) {
      CardStyle.filled => held,
      CardStyle.beside => Row(
        children: [
          title,
          const SizedBox(width: Space.s400),
          Expanded(child: held),
        ],
      ),
      CardStyle.titled || CardStyle.joined => Padding(
        // Further from the subsection before than from its own words.
        padding: EdgeInsets.only(
          top: part.style == CardStyle.joined ? Space.s200 : 0,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Space.s300,
          children: [title, held],
        ),
      ),
    };
  }
}

/// The navbar: "Close" and "Settings", the sections, each a button, with the
/// chosen one's subsections under it, and `version` at its foot.
class _Navbar extends StatelessWidget {
  const _Navbar({
    required this.sections,
    required this.chosen,
    required this.rows,
    required this.seen,
    required this.onChoose,
    required this.onGo,
    required this.version,
  });

  final List<Section> sections;
  final int chosen;
  final List<FocusNode> rows;
  final ValueNotifier<String?> seen;
  final ValueChanged<int> onChoose;
  final ValueChanged<String> onGo;
  final Widget version;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Material(
      color: p.sidebar,
      textStyle: _navbarType,
      child: SizedBox(
        width: _navbarWidth,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(18, 24, Space.s300, 20),
              child: Row(
                children: [
                  IconButton(
                    tooltip: "Close",
                    onPressed: () => Navigator.of(context).pop(),
                    iconSize: 22,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints.tightFor(
                      width: 32,
                      height: 32,
                    ),
                    style: IconButton.styleFrom(
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    ),
                    color: p.foreground,
                    icon: const Icon(LxIcons.close),
                  ),
                  // The sections' names begin here too.
                  const SizedBox(width: 9),
                  Expanded(
                    child: Semantics(
                      header: true,
                      child: Text(
                        "Settings",
                        style: Fonts.fontUI.copyWith(color: p.foreground),
                      ),
                    ),
                  ),
                ],
              ),
            ),
            Expanded(
              child: SingleChildScrollView(
                primary: false,
                padding: const EdgeInsets.symmetric(horizontal: Space.s300),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final (i, section) in this.sections.indexed) ...[
                      Padding(
                        padding: const EdgeInsets.only(bottom: 2),
                        child: _SectionRow(
                          section: section,
                          chosen: i == this.chosen,
                          focus: this.rows[i],
                          onTap: () => this.onChoose(i),
                        ),
                      ),
                      _SubsectionList(
                        parts: section.listed,
                        open: i == this.chosen,
                        seen: this.seen,
                        onGo: this.onGo,
                      ),
                    ],
                  ],
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(
                cardPadding,
                Space.s200,
                Space.s300,
                26,
              ),
              child: Align(
                alignment: Alignment.centerLeft,
                child: this.version,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// A section in the navbar, on a tile while it is the chosen one.
class _SectionRow extends StatefulWidget {
  const _SectionRow({
    required this.section,
    required this.chosen,
    required this.focus,
    required this.onTap,
  });

  final Section section;
  final bool chosen;
  final FocusNode focus;
  final VoidCallback onTap;

  @override
  State<_SectionRow> createState() => _SectionRowState();
}

class _SectionRowState extends State<_SectionRow> {
  /// Whether a click brought the focus, which then doesn't show, as it does
  /// for the keyboard.
  bool clicked = false;

  @override
  void initState() {
    super.initState();
    this.widget.focus.addListener(this.onFocus);
  }

  @override
  void dispose() {
    this.widget.focus.removeListener(this.onFocus);
    super.dispose();
  }

  void onFocus() {
    if (!this.widget.focus.hasFocus && this.clicked) {
      this.setState(() => this.clicked = false);
    }
  }

  void tap() {
    if (!this.widget.focus.hasFocus) this.setState(() => this.clicked = true);
    this.widget.onTap();
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final color = this.widget.chosen ? p.foreground : p.fgSecondary;
    return MergeSemantics(
      child: Semantics(
        button: true,
        selected: this.widget.chosen,
        child: Material(
          color: this.widget.chosen ? p.border : Colors.transparent,
          borderRadius: _tileCorners,
          textStyle: _navbarType,
          child: InkWell(
            focusNode: this.widget.focus,
            focusColor: this.clicked ? Colors.transparent : null,
            borderRadius: _tileCorners,
            onTap: this.tap,
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 40),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 13),
                child: Row(
                  children: [
                    Icon(this.widget.section.icon, size: 18, color: color),
                    const SizedBox(width: Space.s400),
                    Expanded(
                      child: Text(
                        this.widget.section.name,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: Fonts.fontUI.copyWith(
                          color: color,
                          fontSize: Fonts.size200,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// A section's subsections in the navbar, which slide out from under the
/// section's row as it is chosen, and back up under it as another is.
class _SubsectionList extends StatefulWidget {
  const _SubsectionList({
    required this.parts,
    required this.open,
    required this.seen,
    required this.onGo,
  });

  final List<Subsection> parts;

  /// Whether its section is the chosen one.
  final bool open;

  /// The chosen section's subsection in view.
  final ValueNotifier<String?> seen;
  final ValueChanged<String> onGo;

  @override
  State<_SubsectionList> createState() => _SubsectionListState();
}

class _SubsectionListState extends State<_SubsectionList>
    with SingleTickerProviderStateMixin {
  /// How far out it is.
  late final AnimationController out = AnimationController(
    vsync: this,
    duration: _slideTime,
    value: this.widget.open ? 1 : 0,
  );
  late final CurvedAnimation size = CurvedAnimation(
    parent: this.out,
    curve: _slideCurve,
  );

  /// The subsection it marked as it began to slide away.
  String? left;

  @override
  void initState() {
    super.initState();
    // It is built only while some of it shows.
    this.out.addStatusListener((_) => this.setState(() {}));
  }

  @override
  void didUpdateWidget(_SubsectionList old) {
    super.didUpdateWidget(old);
    final open = this.widget.open;
    if (old.open == open) return;
    if (!open) this.left = this.widget.seen.value;
    if (MediaQuery.disableAnimationsOf(this.context)) {
      this.out.value = open ? 1 : 0;
    } else {
      unawaited(open ? this.out.forward() : this.out.reverse());
    }
  }

  @override
  void dispose() {
    this.size.dispose();
    this.out.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final open = this.widget.open;
    if (this.out.isDismissed || this.widget.parts.isEmpty) {
      return const SizedBox.shrink();
    }
    return SizeTransition(
      sizeFactor: this.size,
      // Its last row comes first.
      alignment: Alignment.bottomCenter,
      child: IgnorePointer(
        ignoring: !open,
        child: ExcludeFocus(
          excluding: !open,
          child: ExcludeSemantics(
            excluding: !open,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(0, 2, 0, Space.s200),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (final part in this.widget.parts)
                    ValueListenableBuilder(
                      key: ValueKey(part.id),
                      valueListenable: this.widget.seen,
                      builder: (context, seen, _) => _SubsectionRow(
                        title: part.title!,
                        seen: (open ? seen : this.left) == part.id,
                        still: this.out.isCompleted,
                        onTap: () => this.widget.onGo(part.id),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// A subsection of the chosen section in the navbar, bold while it is the
/// one in view.
class _SubsectionRow extends StatefulWidget {
  const _SubsectionRow({
    required this.title,
    required this.seen,
    required this.still,
    required this.onTap,
  });

  final String title;
  final bool seen;

  /// Whether its list is out, and has stopped sliding.
  final bool still;
  final VoidCallback onTap;

  @override
  State<_SubsectionRow> createState() => _SubsectionRowState();
}

class _SubsectionRowState extends State<_SubsectionRow> {
  /// Whether the pointer is over it.
  bool hovered = false;

  @override
  void didUpdateWidget(_SubsectionRow old) {
    super.didUpdateWidget(old);
    bool shown(_SubsectionRow row) => row.seen && row.still;
    if (!shown(this.widget) || shown(old)) return;
    // Where the navbar scrolls, it shows the one marked. Each scrolls only if
    // the row is past its edge.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!this.mounted) return;
      for (final edge in const [
        ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
        ScrollPositionAlignmentPolicy.keepVisibleAtStart,
      ]) {
        unawaited(
          Scrollable.ensureVisible(this.context, alignmentPolicy: edge),
        );
      }
    });
  }

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: Semantics(
      button: true,
      selected: this.widget.seen,
      child: InkWell(
        borderRadius: _tileCorners,
        // Its words darken instead, as only a section is on a tile.
        hoverColor: Colors.transparent,
        onHover: (hovered) => this.setState(() => this.hovered = hovered),
        onTap: this.widget.onTap,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 28),
          child: Padding(
            // From the edge of the section's name.
            padding: const EdgeInsets.only(left: 47),
            child: Align(
              alignment: Alignment.centerLeft,
              heightFactor: 1,
              child: _SubsectionLabel(
                this.widget.title,
                bold: this.widget.seen,
                dark: this.widget.seen || this.hovered,
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

/// A subsection's title on one line, cut where it doesn't fit. It begins at
/// the same place in either weight. In `bold`, wider than in regular, its
/// letters are set as much closer as it takes to fit where the regular does,
/// so that the bold is never what cuts it.
class _SubsectionLabel extends StatelessWidget {
  const _SubsectionLabel(this.title, {required this.bold, required this.dark});

  final String title;
  final bool bold;

  /// Whether it is in the foreground color, not the secondary one.
  final bool dark;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final regular = DefaultTextStyle.of(context).style.merge(
      Fonts.fontUI.copyWith(
        color: this.dark ? p.foreground : p.fgSecondary,
        fontSize: 13,
      ),
    );
    Text label(TextStyle style) => Text(
      this.title,
      maxLines: 1,
      softWrap: false,
      overflow: TextOverflow.ellipsis,
      style: style,
    );
    if (!this.bold) return label(regular);

    final scaler = MediaQuery.textScalerOf(context);
    double width(TextStyle style) {
      final painter = TextPainter(
        text: TextSpan(text: this.title, style: style),
        textDirection: TextDirection.ltr,
        textScaler: scaler,
        maxLines: 1,
      )..layout();
      final width = painter.width;
      painter.dispose();
      return width;
    }

    final bold = regular.copyWith(fontVariations: [Fonts.weightSemiBold]);
    return LayoutBuilder(
      builder: (context, constraints) {
        final room = constraints.maxWidth;
        final over = width(bold) - room;
        if (over <= 0 || width(regular) > room) return label(bold);
        // A pixel more, as widths are rounded.
        final closer = (over + 1) / this.title.characters.length;
        return label(
          bold.copyWith(letterSpacing: (bold.letterSpacing ?? 0) - closer),
        );
      },
    );
  }
}
