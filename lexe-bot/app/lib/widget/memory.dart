// What a home's agent remembers, under the home in Settings.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ChangeAuthor, HomeView, Intent, SetMemoryIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/memory.dart'
    show changedLine, memoryCount, memoryIntro;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show InCard, PartTitle, confirmForGood, hintStyle, smallButtonOf;

/// What `home`'s agent remembers: the text, which the user may edit, save or
/// clear, and who changed it last. `on` is the account's switch, off of
/// which no new chat starts with it.
class HomeMemory extends StatefulWidget {
  const HomeMemory({
    super.key,
    required this.home,
    required this.on,
    required this.dispatch,
    required this.erases,
    this.reveal = false,
  });

  final HomeView home;
  final bool on;
  final ValueChanged<Intent> dispatch;

  /// Clearing it erases its earlier versions, its notes' records included, as
  /// its question then says.
  final bool erases;

  /// Scrolls into view once built, as Settings opened at it.
  final bool reveal;

  @override
  State<HomeMemory> createState() => _HomeMemoryState();
}

class _HomeMemoryState extends State<HomeMemory> {
  late final TextEditingController field = TextEditingController(
    text: this.kept,
  );

  /// What was kept when the user began to edit; null while the field shows
  /// what is kept.
  String? base;

  String get kept => this.widget.home.memory.text;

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
    // The field follows what is kept until the user edits it, and edits
    // that come to what is kept, as once a save is kept, are no edits.
    if (this.base == null) {
      // Setting it, even to the same text, would move the cursor.
      if (this.field.text != this.kept) this.field.text = this.kept;
    } else if (this.field.text == this.kept) {
      this.base = null;
    }
  }

  @override
  void dispose() {
    this.field.dispose();
    super.dispose();
  }

  void edit(String text) => this.setState(() {
    this.base = text == this.kept ? null : (this.base ?? this.kept);
  });

  /// Puts the kept text back in the field.
  void drop() => this.setState(() {
    this.field.text = this.kept;
    this.base = null;
  });

  void save() => this.widget.dispatch(
    SetMemoryIntent(home: this.widget.home.id, text: this.field.text),
  );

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
    if (!sure) return;
    this.setState(() => this.base = null);
    this.widget.dispatch(SetMemoryIntent(home: this.widget.home.id, text: ""));
  }

  Future<void> showKept() async {
    final sure = await confirmForGood(
      this.context,
      title: "Drop your edits?",
      body: "The field shows what your agent keeps now.",
      action: "Drop edits",
    );
    if (sure) this.drop();
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final home = this.widget.home;
    final memory = home.memory;
    final edited = this.base != null;
    final count = memoryCount(this.field.text, memory.maxLen);
    final changed = changedLine(memory.changed);
    // Who changed what is kept since the user began to edit, if anyone did.
    final changedUnder = edited && this.kept != this.base
        ? memory.changed?.by
        : null;
    final secondary = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.35,
    );
    final quiet = secondary.copyWith(
      color: p.fgTertiary,
      fontSize: Fonts.size100,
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
          if (changedUnder != null) ...[
            const SizedBox(height: Space.s300),
            Semantics(
              liveRegion: true,
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Icon(LxIcons.warning, size: 18, color: p.warning, fill: 1),
                  const SizedBox(width: Space.s200),
                  Expanded(
                    child: Text(
                      changedUnder == ChangeAuthor.agent
                          ? "Your agent changed the memory while you were "
                                "editing."
                          : "The memory changed on another device while you "
                                "were editing.",
                      style: secondary.copyWith(color: p.foreground),
                    ),
                  ),
                ],
              ),
            ),
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                onPressed: this.showKept,
                style: TextButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                ),
                child: const Text("Show the new text"),
              ),
            ),
          ],
          const SizedBox(height: Space.s300),
          TextField(
            controller: this.field,
            onChanged: this.edit,
            minLines: 4,
            maxLines: null,
            keyboardType: TextInputType.multiline,
            style: Fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.4),
            decoration: const InputDecoration(
              hintText:
                  "Nothing yet. Your agent adds to the memory as it learns "
                  "what matters, and you can write here yourself.",
              hintMaxLines: 4,
            ),
          ),
          if (changed != null || count != null)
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
                  if (count != null)
                    Text(
                      count.line,
                      style: quiet.copyWith(
                        color: count.over ? p.error : null,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                ],
              ),
            ),
          if (edited || this.kept.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: Wrap(
                spacing: Space.s200,
                runSpacing: Space.s200,
                children: [
                  if (edited) ...[
                    FilledButton(
                      onPressed: (count?.over ?? false) ? null : this.save,
                      style: smallButtonOf(context),
                      child: const Text("Save"),
                    ),
                    TextButton(
                      onPressed: this.drop,
                      style: smallButtonOf(context),
                      child: const Text("Cancel"),
                    ),
                  ],
                  if (this.kept.isNotEmpty)
                    OutlinedButton(
                      onPressed: this.clear,
                      style: smallButtonOf(context),
                      child: const Text("Clear"),
                    ),
                ],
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
