// What a home's agent remembers, under the home in Settings.

import 'dart:math' show max;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddMemoryEntryIntent,
        ChangeMemoryEntryIntent,
        ClearMemoryIntent,
        HomeView,
        Intent,
        MemoryEntryView,
        RemoveMemoryEntryIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/memory.dart'
    show changedLine, count, daysOf, memoryIntro;
import 'package:lexe_bot/style.dart' show Fonts, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        InCard,
        PartTitle,
        WarningCallout,
        confirmForGood,
        hintStyle,
        smallButtonOf,
        smallFilled,
        smallOutlined,
        smallText;

/// What `home`'s agent remembers: a card for each memory, which the user may
/// edit or delete, one for a memory the user adds, and who changed them last.
/// `on` is the account's switch, off of which no new chat starts with them.
class HomeMemory extends StatefulWidget {
  const HomeMemory({
    super.key,
    required this.home,
    required this.on,
    required this.dispatch,
    required this.erases,
    this.reveal = false,
    this.readOnly = false,
    this.onPair,
  });

  final HomeView home;
  final bool on;
  final ValueChanged<Intent> dispatch;

  /// Deleting a memory erases it, and clearing them all their earlier
  /// versions, as the questions before each then say.
  final bool erases;

  /// Scrolls into view once built, as Settings opened at it.
  final bool reveal;

  /// Keeps saved notes visible when this device cannot write to the home.
  final bool readOnly;

  /// Opens pairing when the home needs a code from this device.
  final VoidCallback? onPair;

  @override
  State<HomeMemory> createState() => _HomeMemoryState();
}

class _HomeMemoryState extends State<HomeMemory> {
  final FocusNode addFocus = FocusNode();

  /// Whether the card of a new memory is open.
  bool adding = false;

  @override
  void initState() {
    super.initState();
    if (!this.widget.reveal) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (this.mounted) Scrollable.ensureVisible(this.context, alignment: 0.5);
    });
  }

  @override
  void didUpdateWidget(HomeMemory oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (this.widget.readOnly) this.adding = false;
  }

  @override
  void dispose() {
    this.addFocus.dispose();
    super.dispose();
  }

  /// Takes the new memory's card away, which `held` the focus or not.
  void added({required bool held}) {
    this.setState(() => this.adding = false);
    if (held) _focusOnceBuilt(this, this.addFocus);
  }

  Future<void> clear() async {
    final sure = await confirmForGood(
      this.context,
      title: "Clear what your agent remembers on ${this.widget.home.name}?",
      body: this.widget.erases
          ? "New chats on ${this.widget.home.name} start without the memory. "
                "The memory's earlier versions are erased from your devices "
                "and our servers. Clearing can't be undone. Chats you already "
                "have keep what they started with."
          : "New chats on ${this.widget.home.name} start without the memory.",
      action: "Clear",
    );
    if (!sure || !this.mounted || this.widget.readOnly) return;
    this.widget.dispatch(ClearMemoryIntent(home: this.widget.home.id));
  }

  /// Shows the saved text and dates without edit controls.
  Widget _readOnly(MemoryEntryView entry, TextStyle quiet) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    spacing: Space.s100,
    children: [
      Text(entry.text),
      for (final day in daysOf(entry)) Text(day, style: quiet),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final home = this.widget.home;
    final memory = home.memory;
    final taken = count(memory.len, memory.maxLen);
    final changed = changedLine(memory.changed);
    final quiet = _quiet(p);
    final buttons = _buttonsSize(context);

    _MemoryCard card(MemoryEntryView? entry) => _MemoryCard(
      home: home,
      entry: entry,
      buttons: buttons,
      dispatch: this.widget.dispatch,
      erases: this.widget.erases,
      onClose: entry == null ? this.added : null,
    );

    return Padding(
      padding: InCard.margin(
        context,
        const EdgeInsets.fromLTRB(48, 0, Space.s200, Space.s300),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const PartTitle("What your agent remembers"),
          const SizedBox(height: Space.s200),
          Text.rich(
            TextSpan(
              children: [
                TextSpan(text: memoryIntro(home)),
                if (!this.widget.on)
                  TextSpan(
                    text: " Memory is off.",
                    style: TextStyle(
                      color: p.foreground,
                      fontVariations: [Fonts.weightMedium],
                    ),
                  ),
              ],
            ),
            style: hintStyle(context),
          ),
          const SizedBox(height: Space.s300),
          if (this.widget.readOnly)
            if (this.widget.onPair case final pair?)
              Align(
                alignment: Alignment.centerLeft,
                child: OutlinedButton(
                  onPressed: pair,
                  child: Text("Pair with ${home.name}"),
                ),
              )
            else
              const Text("This device can read these memories."),
          if (!this.widget.readOnly)
            Align(
              alignment: Alignment.centerLeft,
              child: OutlinedButton(
                focusNode: this.addFocus,
                onPressed: this.adding
                    ? null
                    : () => this.setState(() => this.adding = true),
                style: smallButtonOf(context),
                child: const Text("Add a memory"),
              ),
            ),
          // As far over the cards as the line before it is over it.
          const SizedBox(height: Space.s100),
          if (this.adding)
            Padding(
              key: const ValueKey(#adding),
              padding: const EdgeInsets.only(top: Space.s200),
              child: card(null),
            )
          else if (memory.entries.isEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Text(
                this.widget.readOnly
                    ? "Nothing yet."
                    : "Nothing yet. Your agent adds memories as it learns what "
                          "matters, and you can add one yourself.",
                style: _secondary(p),
              ),
            ),
          // By its id, a card that moves in the list keeps its state.
          for (final entry in memory.entries)
            Padding(
              key: ValueKey((entry.id, this.widget.readOnly)),
              padding: const EdgeInsets.only(top: Space.s200),
              child: this.widget.readOnly
                  ? _readOnly(entry, quiet)
                  : card(entry),
            ),
          if (changed != null || taken != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(
                    child: changed == null
                        ? const SizedBox.shrink()
                        : Text(changed, style: quiet),
                  ),
                  if (taken != null)
                    Text(
                      taken.line,
                      style: quiet.copyWith(
                        color: taken.over ? p.error : null,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                ],
              ),
            ),
          if (!this.widget.readOnly && memory.entries.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: Align(
                alignment: Alignment.centerLeft,
                child: OutlinedButton(
                  onPressed: this.clear,
                  style: smallButtonOf(context),
                  child: const Text("Clear"),
                ),
              ),
            ),
          const SizedBox(height: Space.s300),
          Text(
            "A chat keeps the memory it started with, so changes show only "
            "in new chats.",
            style: quiet,
          ),
        ],
      ),
    );
  }
}

/// A memory of `home`: its text and its days, which the user may edit in
/// place or delete. Without an `entry`, a new one, in editing from the first.
class _MemoryCard extends StatefulWidget {
  const _MemoryCard({
    required this.home,
    required this.entry,
    required this.buttons,
    required this.dispatch,
    required this.erases,
    required this.onClose,
  });

  final HomeView home;
  final MemoryEntryView? entry;

  /// As [_buttonsSize] measures them.
  final Size buttons;
  final ValueChanged<Intent> dispatch;

  /// As [HomeMemory.erases].
  final bool erases;

  /// Told once a new one is kept or cancelled, and whether the focus was in
  /// its card.
  final void Function({required bool held})? onClose;

  @override
  State<_MemoryCard> createState() => _MemoryCardState();
}

class _MemoryCardState extends State<_MemoryCard> {
  late final TextEditingController field = TextEditingController(
    text: this.kept,
  );

  final FocusNode cardFocus = FocusNode();
  final FocusNode editFocus = FocusNode();
  final FocusNode fieldFocus = FocusNode();

  /// The memory's text when the user began to edit; null at rest.
  String? base;

  /// The text last saved and the ids of the memories there were then, until
  /// the user types on.
  ({String text, Set<String> before})? sent;

  String get kept => this.widget.entry?.text ?? "";

  /// Whether the memory shows what was last saved.
  bool get saved => switch ((this.sent, this.widget.entry)) {
    (null, _) => false,
    (final sent?, null) => this.widget.home.memory.entries.any(
      (entry) => entry.text == sent.text && !sent.before.contains(entry.id),
    ),
    (final sent?, final entry?) => entry.text == sent.text,
  };

  /// Whether the card has its page's focus, which a dialog over the page only
  /// borrows. False while such a dialog is open.
  bool get held {
    if (!(ModalRoute.of(this.context)?.isCurrent ?? true)) return false;
    final page = FocusScope.of(this.context, createDependency: false);
    return page.focusedChild?.ancestors.contains(this.cardFocus) ?? false;
  }

  @override
  void initState() {
    super.initState();
    if (this.widget.entry != null) return;
    this.base = "";
    _focusOnceBuilt(this, this.fieldFocus);
  }

  @override
  void didUpdateWidget(_MemoryCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (this.base == null) {
      this.follow();
    } else if (this.saved) {
      // Closing builds the block too, which is building now.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (this.mounted && this.saved) this.close();
      });
    }
  }

  @override
  void dispose() {
    this.field.dispose();
    this.cardFocus.dispose();
    this.editFocus.dispose();
    this.fieldFocus.dispose();
    super.dispose();
  }

  /// Has the field show the memory's text.
  void follow() {
    if (this.field.text != this.kept) this.field.text = this.kept;
  }

  /// Starts to edit, with the caret at the text's end.
  void edit() {
    this.setState(() {
      this.base = this.kept;
      this.field.selection = TextSelection.collapsed(offset: this.kept.length);
    });
    _focusOnceBuilt(this, this.fieldFocus);
  }

  /// Ends the editing, and drops what was typed.
  void close() {
    final held = this.held;
    if (this.widget.onClose case final onClose?) return onClose(held: held);
    this.setState(() {
      this.base = null;
      this.sent = null;
      this.follow();
    });
    if (held) _focusOnceBuilt(this, this.editFocus);
  }

  /// Sends what was typed. The card stays in editing until the memory shows
  /// it, so that a refused save keeps the user's text.
  void save() {
    final text = this.field.text.trim();
    final home = this.widget.home;
    final entry = this.widget.entry;
    if (text == entry?.text) return this.close();
    this.setState(() {
      this.sent = (
        text: text,
        before: {for (final entry in home.memory.entries) entry.id},
      );
    });
    this.widget.dispatch(
      entry == null
          ? AddMemoryEntryIntent(home: home.id, text: text)
          : ChangeMemoryEntryIntent(home: home.id, id: entry.id, text: text),
    );
  }

  Future<void> delete(MemoryEntryView entry) async {
    final home = this.widget.home;
    final sure = await confirmForGood(
      this.context,
      title: "Delete this memory?",
      body: this.widget.erases
          ? "New chats on ${home.name} start without it. The memory is erased "
                "from your devices and our servers. Deleting can't be undone. "
                "Chats you already have keep what they started with."
          : "New chats on ${home.name} start without it.",
      action: "Delete",
    );
    if (!sure || !this.mounted) return;
    this.widget.dispatch(RemoveMemoryEntryIntent(home: home.id, id: entry.id));
  }

  /// Puts the memory's new text in place of the user's edits, once they
  /// agree.
  Future<void> showKept() async {
    final sure = await confirmForGood(
      this.context,
      title: "Drop your edits?",
      body: "The card shows what your agent keeps now.",
      action: "Drop edits",
    );
    if (sure && this.mounted) this.close();
  }

  @override
  Widget build(BuildContext context) {
    final box = Theme.of(context).inputDecorationTheme;
    final entry = this.widget.entry;
    final editing = this.base != null;
    final changedUnder =
        editing &&
        entry != null &&
        this.kept != this.base &&
        this.kept != this.sent?.text;
    // Android's handle for the caret hangs under it, and takes the taps there
    // also while it is hidden: the buttons stand clear of it.
    final lowered =
        editing &&
        !changedUnder &&
        Theme.of(context).platform == TargetPlatform.android;

    return Semantics(
      container: true,
      explicitChildNodes: true,
      // A press on a button leaves the field its focus.
      child: TextFieldTapRegion(
        enabled: editing,
        child: Focus(
          focusNode: this.cardFocus,
          canRequestFocus: false,
          skipTraversal: true,
          includeSemantics: false,
          child: ListenableBuilder(
            listenable: this.fieldFocus,
            // The border, wider with the focus, takes no room.
            builder: (context, child) => DecoratedBox(
              decoration: ShapeDecoration(
                color: box.fillColor,
                shape: this.fieldFocus.hasFocus
                    ? box.focusedBorder!
                    : box.enabledBorder!,
              ),
              child: child,
            ),
            child: Stack(
              children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    Space.s400,
                    Space.s300,
                    Space.s400,
                    Space.s200,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      this.text(editing: editing),
                      if (changedUnder) this.callout(),
                      const SizedBox(height: Space.s100),
                      _Days(
                        entry == null ? const [] : daysOf(entry),
                        buttons: this.widget.buttons,
                        lowered: lowered,
                      ),
                    ],
                  ),
                ),
                Positioned(
                  right: Space.s400 - _reach,
                  bottom: 0,
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    spacing: _buttonGap,
                    children: editing || entry == null
                        ? this.editingButtons(lowered: lowered)
                        : this.restingButtons(entry),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// The memory's text: one field at rest and in editing, so that nothing
  /// moves between the two. At rest it takes no press and no focus, and a
  /// screen reader reads it as plain text.
  Widget text({required bool editing}) => Semantics(
    label: switch (this.widget.entry) {
      null => "New memory",
      _ when editing => "Memory",
      final entry => entry.text,
    },
    child: ExcludeSemantics(
      excluding: !editing,
      child: ExcludeFocus(
        excluding: !editing,
        child: IgnorePointer(
          ignoring: !editing,
          child: TextField(
            controller: this.field,
            focusNode: this.fieldFocus,
            readOnly: !editing,
            // A card whose save was refused doesn't close later, as the
            // memory happens to come to that text.
            onChanged: (_) => this.setState(() => this.sent = null),
            maxLines: null,
            keyboardType: TextInputType.multiline,
            style: Fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.4),
            // The card is its box.
            decoration: null,
          ),
        ),
      ),
    ),
  );

  /// Says that the memory changed under the user's edit, and offers its new
  /// text.
  Widget callout() {
    final p = LxPalette.of(this.context);
    return Padding(
      padding: const EdgeInsets.only(top: Space.s200, bottom: Space.s100),
      child: WarningCallout(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Semantics(
              liveRegion: true,
              child: Text(
                "This memory changed while you were editing.",
                style: _secondary(p).copyWith(color: p.foreground),
              ),
            ),
            const SizedBox(height: Space.s200),
            OutlinedButton(
              onPressed: this.showKept,
              style: smallOutlined(),
              child: const Text("Show the new text"),
            ),
          ],
        ),
      ),
    );
  }

  List<Widget> restingButtons(MemoryEntryView entry) => [
    _RowButton(
      key: const ValueKey(#edit),
      // Over the text or the days, which take no press at rest.
      above: Space.s300,
      child: TextButton(
        focusNode: this.editFocus,
        onPressed: this.edit,
        style: _inRow(smallText()),
        child: const Text("Edit"),
      ),
    ),
    _RowButton(
      key: const ValueKey(#delete),
      above: Space.s300,
      child: TextButton(
        onPressed: () => this.delete(entry),
        style: _inRow(smallText(color: LxPalette.of(this.context).error)),
        child: const Text("Delete"),
      ),
    ),
  ];

  /// Once `lowered`, with as much room over them as the resting ones have.
  List<Widget> editingButtons({required bool lowered}) => [
    _RowButton(
      key: const ValueKey(#save),
      // Else up to the field, whose last line is the user's to press.
      above: lowered ? Space.s300 : Space.s100,
      child: FilledButton(
        onPressed: this.field.text.trim().isEmpty ? null : this.save,
        style: _inRow(smallFilled()),
        child: const Text("Save"),
      ),
    ),
    _RowButton(
      key: const ValueKey(#cancel),
      above: lowered ? Space.s300 : Space.s100,
      child: TextButton(
        onPressed: this.close,
        style: _inRow(smallText()),
        child: const Text("Cancel"),
      ),
    ),
  ];
}

/// A button at a card's lower edge, `child`. A phone's tap target is the
/// button and the room around it: `above` it, and under it to the card's
/// edge.
class _RowButton extends StatelessWidget {
  const _RowButton({super.key, required this.above, required this.child});

  final double above;
  final ButtonStyleButton child;

  @override
  Widget build(BuildContext context) {
    final padded =
        Theme.of(context).materialTapTargetSize == MaterialTapTargetSize.padded;
    final button = Padding(
      padding: EdgeInsets.only(top: this.above, bottom: Space.s200),
      child: this.child,
    );
    if (!padded) return button;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      excludeFromSemantics: true,
      onTap: this.child.onPressed,
      child: button,
    );
  }
}

/// A memory's `days`, if it has any, with the room that a card's `buttons`
/// take at its lower right: beside the last line of the days where they fit
/// there, else under it, and always under it once `lowered`. Days too long
/// for a line part between the two where the buttons fit beside the second,
/// and else wrap as text does.
class _Days extends StatelessWidget {
  const _Days(this.days, {required this.buttons, required this.lowered});

  final List<String> days;
  final Size buttons;
  final bool lowered;

  @override
  Widget build(BuildContext context) {
    final under = Space.s100 + this.buttons.height;
    if (this.days.isEmpty) {
      return SizedBox(height: this.buttons.height + (this.lowered ? under : 0));
    }
    // The last line is as high as the buttons, whose words then stand on its
    // words' line, clear of the line over it.
    final size = MediaQuery.textScalerOf(context).scale(Fonts.size100);
    final style = DefaultTextStyle.of(context).style.merge(
      _secondary(LxPalette.of(context)).copyWith(
        fontSize: Fonts.size100,
        height: this.buttons.height / size,
        leadingDistribution: TextLeadingDistribution.even,
      ),
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        final room = width + _reach - Space.s300 - this.buttons.width;
        // Where the last line of `text` starts here, and whether the buttons
        // fit beside it.
        ({int last, bool beside}) lay(String text) => _measure(
          context,
          text,
          style,
          maxWidth: width,
          (painter) => (
            last: painter
                .getLineBoundary(TextPosition(offset: text.length - 1))
                .start,
            beside: painter.computeLineMetrics().last.width <= room,
          ),
        );

        var text = this.days.join(" · ");
        var laid = lay(text);
        if (laid.last > 0) {
          final parted = this.days.join("\n");
          final each = lay(parted);
          if (each.beside) (text, laid) = (parted, each);
        }
        final beside = laid.beside && !this.lowered;
        return Padding(
          padding: EdgeInsets.only(bottom: beside ? 0 : under),
          child: Text.rich(
            TextSpan(
              children: [
                // The lines over the last stand closer.
                TextSpan(
                  text: text.substring(0, laid.last),
                  style: const TextStyle(height: 1.5),
                ),
                TextSpan(text: text.substring(laid.last)),
              ],
            ),
            style: style,
          ),
        );
      },
    );
  }
}

/// How far a card's last button reaches into the card's padding: by its own,
/// so that its word ends where the text's column does.
const double _reach = Space.s300;

/// The room between a card's two buttons.
const double _buttonGap = Space.s100;

/// The room a card's buttons take: that of the wider of its two pairs, so
/// that "Edit" moves nothing.
Size _buttonsSize(BuildContext context) {
  final style = smallText();
  final small = style.minimumSize!.resolve(const {})!;
  final least = style.visualDensity!.effectiveConstraints(
    BoxConstraints(minWidth: small.width, minHeight: small.height),
  );
  final padding = style.padding!.resolve(const {})!.horizontal;
  Size button(String label) {
    final words = _measure(
      context,
      label,
      style.textStyle!.resolve(const {})!,
      (text) => text.size,
    );
    return least.constrain(Size(words.width + padding, words.height));
  }

  final (edit, delete) = (button("Edit"), button("Delete"));
  final (save, cancel) = (button("Save"), button("Cancel"));
  return Size(
    max(edit.width + delete.width, save.width + cancel.width) + _buttonGap,
    edit.height,
  );
}

/// What `read` reads of `text`, laid out in `style` as a [Text] lays it out.
T _measure<T>(
  BuildContext context,
  String text,
  TextStyle style,
  T Function(TextPainter text) read, {
  double maxWidth = double.infinity,
}) {
  final painter = TextPainter(
    text: TextSpan(text: text, style: style),
    locale: Localizations.maybeLocaleOf(context),
    textDirection: Directionality.of(context),
    textScaler: MediaQuery.textScalerOf(context),
  )..layout(maxWidth: maxWidth);
  final measured = read(painter);
  painter.dispose();
  return measured;
}

/// `style` as tall on a phone as on a desktop: [_RowButton] makes the room
/// for a finger.
ButtonStyle _inRow(ButtonStyle style) =>
    style.copyWith(tapTargetSize: MaterialTapTargetSize.shrinkWrap);

/// Focuses `node` once `state` has built what takes the focus.
void _focusOnceBuilt(State state, FocusNode node) =>
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (state.mounted) node.requestFocus();
    });

TextStyle _secondary(LxPalette p) => Fonts.fontUI.copyWith(
  color: p.fgSecondary,
  fontSize: Fonts.size200,
  height: 1.35,
);

TextStyle _quiet(LxPalette p) =>
    _secondary(p).copyWith(color: p.fgTertiary, fontSize: Fonts.size100);
