// Where a routine posts, in its form, as the web's
// `routines/PostingTo.svelte` asks it.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatRoutineChatView,
        FreshRoutineChatView,
        OwnRoutineChatView,
        RoutineChatView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show Marked, WholeWords, WordedField, fitsWords;

/// What "The same chat each time" stands for: a chat that exists, or one yet
/// to be made.
enum _Same { chat, own }

/// A routine's "Posting to" choice: the same chat each time, or a new one.
/// Under the first, an inset has two radios, for a chat that exists and one
/// yet to be made, the chosen one's field right under it. It remembers what
/// each was left at while it shows.
class PostingTo extends StatefulWidget {
  const PostingTo({
    super.key,
    required this.chatDeleted,
    required this.chats,
    required this.defaultName,
    required this.loading,
    required this.maxName,
    required this.onPick,
    required this.posts,
  });

  /// The chat to make takes the place of one that was deleted.
  final bool chatDeleted;

  /// The home's chats.
  final List<({String id, String label})> chats;

  /// The name the chat to make gets if none is typed, "" if not known yet.
  final String defaultName;

  /// The routine's own chat, if `chats` lacks it as it is still loading.
  final ChatRoutineChatView? loading;

  /// The most characters of the name of the chat to make.
  final int maxName;
  final ValueChanged<RoutineChatView> onPick;

  /// What is chosen. A chat to make has its name as typed.
  final RoutineChatView posts;

  @override
  State<PostingTo> createState() => _PostingToState();
}

class _PostingToState extends State<PostingTo> {
  /// The name field's text, which follows what is chosen.
  final TextEditingController name = TextEditingController();

  /// The chat last chosen, and the name last typed for one to make.
  ChatRoutineChatView? lastChat;
  String? lastName;

  /// What "The same chat each time" last stood for.
  _Same lastSame = _Same.own;

  @override
  void initState() {
    super.initState();
    this.showName();
  }

  @override
  void didUpdateWidget(PostingTo old) {
    super.didUpdateWidget(old);
    this.showName();
  }

  @override
  void dispose() {
    this.name.dispose();
    super.dispose();
  }

  /// Shows the chosen name, unless it is what was typed.
  void showName() {
    if (this.widget.posts case OwnRoutineChatView(:final name)) {
      final text = name ?? "";
      if (this.name.text != text) this.name.text = text;
    }
  }

  /// A home with no chats offers no existing one.
  bool get offersChats =>
      this.widget.chats.isNotEmpty || this.widget.loading != null;

  /// Chooses `next`, and remembers what it was before.
  void pick(RoutineChatView next) {
    switch (this.widget.posts) {
      case final ChatRoutineChatView posts:
        this.lastChat = posts;
        this.lastSame = _Same.chat;
      case OwnRoutineChatView(:final name):
        this.lastName = name;
        this.lastSame = _Same.own;
      case FreshRoutineChatView():
    }
    this.widget.onPick(next);
  }

  void pickSame(_Same same) {
    final chats = [
      for (final chat in this.widget.chats) ChatRoutineChatView(id: chat.id),
    ];
    final chat = chats.contains(this.lastChat)
        ? this.lastChat
        : this.widget.loading ?? chats.firstOrNull;
    this.pick(
      same == _Same.chat && chat != null
          ? chat
          : OwnRoutineChatView(name: this.lastName),
    );
  }

  @override
  Widget build(BuildContext context) {
    final posts = this.widget.posts;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s300,
      children: [
        SegmentedButton<bool>(
          // Where the words need two lines, "each time" is the second.
          segments: const [
            ButtonSegment(
              value: false,
              label: WholeWords(
                "The same chat each\u00a0time",
                textAlign: TextAlign.center,
              ),
            ),
            ButtonSegment(
              value: true,
              label: WholeWords(
                "A new chat each\u00a0time",
                textAlign: TextAlign.center,
              ),
            ),
          ],
          selected: {posts is FreshRoutineChatView},
          showSelectedIcon: false,
          // As round at the ends as a button of one line: any rounder, and a
          // taller one's would cut into its words.
          style: SegmentedButton.styleFrom(
            shape: const RoundedRectangleBorder(
              borderRadius: BorderRadius.all(Radius.circular(20)),
            ),
          ),
          onSelectionChanged: (fresh) => fresh.single
              ? this.pick(const FreshRoutineChatView())
              : this.pickSame(this.lastSame),
        ),
        if (posts is! FreshRoutineChatView)
          Material(
            color: LxPalette.of(context).sunken,
            borderRadius: BorderRadius.circular(LxRadius.r300),
            child: Padding(
              padding: const EdgeInsets.all(Space.s300),
              child: this.offersChats
                  ? this.choices(posts)
                  : this.nameField(context),
            ),
          ),
      ],
    );
  }

  /// The two radios, and the chosen one's field.
  Widget choices(RoutineChatView posts) => LayoutBuilder(
    builder: (context, room) {
      // Under its radio's words, where it has the room there.
      final indent = room.maxWidth < 240 ? 0.0 : _Option.indent;
      Widget field(Widget child) => Padding(
        padding: EdgeInsets.only(
          left: indent,
          top: MediaQuery.textScalerOf(context).scale(Space.s200),
          bottom: Space.s200,
        ),
        child: child,
      );
      return RadioGroup<_Same>(
        groupValue: posts is OwnRoutineChatView ? _Same.own : _Same.chat,
        onChanged: (same) {
          if (same != null) this.pickSame(same);
        },
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const _Option(value: _Same.chat, label: "Use an existing chat"),
            if (posts is ChatRoutineChatView)
              field(this.chatField(context, posts)),
            const _Option(
              value: _Same.own,
              label: "Create a new chat for this routine",
            ),
            if (posts is OwnRoutineChatView) field(this.nameField(context)),
          ],
        ),
      );
    },
  );

  Widget chatField(BuildContext context, ChatRoutineChatView posts) {
    final items = [
      for (final (:id, :label) in this.widget.chats)
        DropdownMenuItem(
          value: ChatRoutineChatView(id: id),
          child: Text(label, overflow: TextOverflow.ellipsis),
        ),
    ];
    final listed = items.any((item) => item.value == posts);
    return WordedField(
      label: "Chat",
      // The menu's rows, which the field is as tall as, bring their own room.
      decoration: InputDecoration(
        contentPadding: EdgeInsets.symmetric(
          horizontal: Space.s400,
          vertical: MediaQuery.textScalerOf(context).scale(Space.s100),
        ),
      ),
      field: (decoration) => DropdownButtonFormField<ChatRoutineChatView>(
        // Null while it is still loading, which the hint then says.
        initialValue: listed ? posts : null,
        decoration: decoration,
        // Only then, as the field is as tall as its hint even where a chat
        // shows.
        hint: listed
            ? null
            : Padding(
                padding: EdgeInsets.symmetric(
                  vertical: MediaQuery.textScalerOf(context).scale(Space.s200),
                ),
                child: const WholeWords("A chat still loading"),
              ),
        isDense: false,
        isExpanded: true,
        itemHeight: null,
        // While the home has no other chat listed, there is none to pick.
        onChanged: items.isEmpty
            ? null
            : (chat) {
                if (chat != null) this.pick(chat);
              },
        items: items,
      ),
    );
  }

  Widget nameField(BuildContext context) {
    final note = this.widget.chatDeleted
        ? "This routine's previous chat was deleted."
        : !this.offersChats
        ? "The routine's first run makes the chat."
        : null;
    final field = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s200,
      children: [
        WordedField(
          label: "Chat name (optional)",
          decoration: InputDecoration(
            counterText: "",
            // The name it gets shows without a focus, as on the web.
            floatingLabelBehavior: FloatingLabelBehavior.always,
            hintMaxLines: 1,
            hintText: this.widget.defaultName,
          ),
          field: (decoration) => TextField(
            controller: this.name,
            maxLength: this.widget.maxName,
            onChanged: (name) =>
                this.pick(OwnRoutineChatView(name: name.isEmpty ? null : name)),
            decoration: decoration,
          ),
        ),
        if (note != null)
          Text(
            note,
            style: context.fonts.fontUI.copyWith(
              color: LxPalette.of(context).fgSecondary,
              fontSize: Fonts.size100,
            ),
          ),
      ],
    );
    // Read with its note, and apart from the radios.
    return Semantics(container: true, child: field);
  }
}

/// A radio of the group, and its words, which choose it too.
class _Option extends StatelessWidget {
  const _Option({required this.value, required this.label});

  final _Same value;
  final String label;

  static const double _mark = 32;
  static const double _gap = Space.s100;

  /// How far in its words start.
  static const double indent = _mark + _gap;

  @override
  Widget build(BuildContext context) {
    final style = context.fonts.fontUI.copyWith(
      color: LxPalette.of(context).foreground,
      fontSize: Fonts.size200,
    );
    final group = RadioGroup.maybeOf<_Same>(context)!;
    return MergeSemantics(
      child: InkWell(
        // One that is chosen stays as it is.
        onTap: () {
          if (group.groupValue != this.value) group.onChanged(this.value);
        },
        borderRadius: BorderRadius.circular(LxRadius.r200),
        canRequestFocus: false,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 44),
          child: Marked(
            align: CrossAxisAlignment.center,
            mark: SizedBox.square(
              dimension: _mark,
              child: Radio<_Same>(
                value: this.value,
                materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                visualDensity: VisualDensity.compact,
              ),
            ),
            width: _mark,
            gap: _gap,
            fits: (width) => fitsWords(context, width, [(this.label, style)]),
            child: WholeWords(this.label, style: style),
          ),
        ),
      ),
    );
  }
}
