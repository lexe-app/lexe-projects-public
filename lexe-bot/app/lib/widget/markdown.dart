// The core's parsed markdown as native widgets, with no web view or HTML.

import 'dart:async' show unawaited;
import 'dart:math' as math;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as md;
import 'package:flutter/gestures.dart' show TapGestureRecognizer;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderProxyBox;
import 'package:lexe_bot/pace.dart' show FrameClock, PaceClock, Pacer;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxCodeColors, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show FadedEdgesState, SidewaysScroll, WrapButton, WrappableLines, copyText;
import 'package:lexe_bot/widget/highlight.dart' show highlight;
import 'package:lexe_bot/widget/math.dart' show drawnMath, mathText;
import 'package:url_launcher/url_launcher.dart' as url_launcher;

/// Opens the file, or the `folder`, at `path` on a home's computer.
typedef OpenFile = void Function(String path, {bool folder});

/// Markdown blocks, in a column. Blocks that didn't change since the last
/// build keep their widgets, so a streaming reply redraws only its tail.
class Markdown extends StatefulWidget {
  const Markdown({
    super.key,
    required this.blocks,
    this.color,
    this.streaming = false,
    this.breaks = false,
    this.roomyTables = false,
    this.blockKey,
    this.onFile,
  });

  final List<md.MdBlock> blocks;

  /// The text's color, if not the foreground's.
  final Color? color;

  /// Whether the last block still grows, so that its code shows plain until
  /// it is done, rather than coloured afresh at each token.
  final bool streaming;

  /// Whether a line break in a paragraph's source draws as one, as a chat
  /// sets, rather than as a space, as CommonMark has it for a file.
  final bool breaks;

  /// Whether a table's columns keep their cells' natural width, up to a cap,
  /// though the table must then scroll sideways, rather than narrow to fit.
  final bool roomyTables;

  /// The key of the chat's block it is in, by which its code blocks keep
  /// whether they wrap in the list's [PageStorage], so that it outlives them
  /// as the block scrolls out of the list and back; or null to keep it only
  /// while they show.
  final String? blockKey;

  /// Opens a link to a file on the chat's computer, or null to draw one as
  /// its text.
  final OpenFile? onFile;

  @override
  State<Markdown> createState() => _MarkdownState();
}

class _MarkdownState extends State<Markdown> {
  List<md.MdBlock> built = const [];
  List<Widget> widgets = const [];
  Object? builtWith;

  /// The block built with its code plain, as still growing, if any.
  int? builtGrowing;

  /// The footnotes' notes, by number, for their references to scroll to.
  final Map<int, GlobalKey> notes = {};

  GlobalKey note(int number) => this.notes.putIfAbsent(number, GlobalKey.new);

  @override
  Widget build(BuildContext context) {
    final style = MarkdownStyle.of(
      context,
      this.widget.color,
      breaks: this.widget.breaks,
      roomyTables: this.widget.roomyTables,
    );
    final blocks = this.widget.blocks;
    // A new style rebuilds every block.
    if (!identical(this.builtWith, style) && this.builtWith != style) {
      this.built = const [];
    }
    final growing = this.widget.streaming ? blocks.length - 1 : null;
    final widgets = List<Widget>.generate(blocks.length, (i) {
      final unchanged =
          i < this.built.length &&
          this.built[i] == blocks[i] &&
          (i == growing) == (i == this.builtGrowing);
      return unchanged
          ? this.widgets[i]
          : _BlockSpacing(
              first: i == 0,
              block: blocks[i],
              child: _block(
                blocks[i],
                i == growing ? style.plain : style,
                "$i",
              ),
            );
    });
    this.built = blocks;
    this.widgets = widgets;
    this.builtWith = style;
    this.builtGrowing = growing;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: widgets,
    );
  }
}

/// A message's [Markdown], whose redraws while it streams are paced by what
/// they cost: see `pace.dart`.
class PacedMarkdown extends StatefulWidget {
  const PacedMarkdown({
    super.key,
    required this.blocks,
    required this.streaming,
    this.color,
    this.breaks = false,
    this.blockKey,
    this.onFile,
    this.clock,
  });

  final List<md.MdBlock> blocks;

  /// As [Markdown.streaming].
  final bool streaming;

  /// As [Markdown.breaks].
  final bool breaks;

  /// The text's color, if not the foreground's.
  final Color? color;

  /// As [Markdown.blockKey].
  final String? blockKey;

  /// As [Markdown.onFile].
  final OpenFile? onFile;

  /// The pacer's clock: a [FrameClock], unless a test gives its own.
  final PaceClock? clock;

  @override
  State<PacedMarkdown> createState() => _PacedMarkdownState();
}

class _PacedMarkdownState extends State<PacedMarkdown> {
  /// The markdown last drawn: the same widget until the next draw, so that a
  /// held draw rebuilds nothing.
  late Widget markdown = this.markdownOf(this.widget);

  /// Paces whole widgets, so that each draw shows its blocks with the
  /// `streaming` they came with.
  late final Pacer<PacedMarkdown> pacer = Pacer(
    draw: (paced) =>
        this.setState(() => this.markdown = this.markdownOf(paced)),
    clock: this.widget.clock ?? FrameClock(),
  );

  Widget markdownOf(PacedMarkdown paced) => Markdown(
    blocks: paced.blocks,
    color: paced.color,
    streaming: paced.streaming,
    breaks: paced.breaks,
    blockKey: paced.blockKey,
    onFile: paced.onFile,
  );

  @override
  void didUpdateWidget(PacedMarkdown old) {
    super.didUpdateWidget(old);
    this.pacer.update(this.widget, streaming: this.widget.streaming);
  }

  @override
  void dispose() {
    this.pacer.stop();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => this.markdown;
}

/// How markdown draws: its text styles, from the theme, and its breaks.
@immutable
class MarkdownStyle {
  const MarkdownStyle({
    required this.body,
    required this.code,
    required this.palette,
    required this.fonts,
    required this.codeColors,
    required this.breaks,
    required this.roomyTables,
  });

  factory MarkdownStyle.of(
    BuildContext context,
    Color? color, {
    required bool breaks,
    required bool roomyTables,
  }) {
    final p = LxPalette.of(context);
    final fonts = context.fonts;
    return MarkdownStyle(
      body: fonts.fontBody.copyWith(color: color ?? p.foreground),
      code: Fonts.fontMono.copyWith(color: color ?? p.foreground),
      palette: p,
      fonts: fonts,
      codeColors: LxCodeColors.of(context),
      breaks: breaks,
      roomyTables: roomyTables,
    );
  }

  final TextStyle body;
  final TextStyle code;
  final LxPalette palette;
  final Fonts fonts;

  /// Code blocks' token colours, or null to show their code plain.
  final LxCodeColors? codeColors;

  /// As [Markdown.breaks].
  final bool breaks;

  /// As [Markdown.roomyTables].
  final bool roomyTables;

  /// This style, with code blocks plain.
  MarkdownStyle get plain => MarkdownStyle(
    body: this.body,
    code: this.code,
    palette: this.palette,
    fonts: this.fonts,
    codeColors: null,
    breaks: this.breaks,
    roomyTables: this.roomyTables,
  );

  TextStyle heading(int level) => this.body.copyWith(
    fontSize: switch (level) {
      1 => Fonts.size600,
      2 => Fonts.size500,
      3 => Fonts.size400,
      _ => Fonts.size300,
    },
    height: 1.3,
    letterSpacing: level <= 2 ? -0.4 : -0.2,
    fontVariations: [this.fonts.weightSemiBold],
  );

  @override
  bool operator ==(Object other) =>
      other is MarkdownStyle &&
      other.body == this.body &&
      other.code == this.code &&
      other.palette == this.palette &&
      other.fonts == this.fonts &&
      other.codeColors == this.codeColors &&
      other.breaks == this.breaks &&
      other.roomyTables == this.roomyTables;

  @override
  int get hashCode => Object.hash(
    this.body,
    this.code,
    this.palette,
    this.fonts,
    this.codeColors,
    this.breaks,
    this.roomyTables,
  );
}

/// The space above a block: none above the first, more above a heading.
class _BlockSpacing extends StatelessWidget {
  const _BlockSpacing({
    required this.first,
    required this.block,
    required this.child,
  });

  final bool first;
  final md.MdBlock block;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final top = switch (this.block) {
      _ when this.first => 0.0,
      md.HeadingMdBlock() => Space.s500,
      _ => Space.s300,
    };
    return Padding(
      padding: EdgeInsets.only(top: top),
      child: this.child,
    );
  }
}

/// `block`, at `path` in its markdown, as `2.0.1` for the second block of the
/// first item of the list that is the third block.
Widget _block(md.MdBlock block, MarkdownStyle style, String path) =>
    switch (block) {
      md.ParagraphMdBlock(:final inlines) => _Inlines(
        inlines: inlines,
        style: style.body,
        markdown: style,
      ),
      md.HeadingMdBlock(:final level, :final inlines) => Semantics(
        header: true,
        child: _Inlines(
          inlines: inlines,
          style: style.heading(level),
          markdown: style,
        ),
      ),
      md.QuoteMdBlock(:final blocks) => _Quote(
        blocks: blocks,
        style: style,
        path: path,
      ),
      md.ListMdBlock(:final start, :final items) => _List(
        start: start,
        items: items,
        style: style,
        path: path,
      ),
      md.CodeMdBlock(:final lang, :final text) => CodeBlock(
        lang: lang,
        text: text,
        path: path,
        colors: style.codeColors,
      ),
      md.TableMdBlock(:final align, :final head, :final rows) => _Table(
        align: align,
        head: head,
        rows: rows,
        style: style,
      ),
      md.RuleMdBlock() => Padding(
        padding: const EdgeInsets.symmetric(vertical: Space.s200),
        child: Divider(color: style.palette.border),
      ),
      md.FootnotesMdBlock(:final notes) => _Footnotes(
        notes: notes,
        style: style,
        path: path,
      ),
    };

/// Blocks inside a quote or a list item at `path`, spaced as at the top
/// level.
Widget _blocks(List<md.MdBlock> blocks, MarkdownStyle style, String path) =>
    Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (i, block) in blocks.indexed)
          _BlockSpacing(
            first: i == 0,
            block: block,
            child: _block(block, style, "$path.$i"),
          ),
      ],
    );

/// A run of inlines, as one selectable paragraph. Owns its links' tap
/// recognizers.
class _Inlines extends StatefulWidget {
  const _Inlines({
    required this.inlines,
    required this.style,
    required this.markdown,
  });

  final List<md.Inline> inlines;
  final TextStyle style;
  final MarkdownStyle markdown;

  @override
  State<_Inlines> createState() => _InlinesState();
}

class _InlinesState extends State<_Inlines> {
  final List<TapGestureRecognizer> recognizers = [];

  @override
  void dispose() {
    this.disposeRecognizers();
    super.dispose();
  }

  void disposeRecognizers() {
    for (final recognizer in this.recognizers) {
      recognizer.dispose();
    }
    this.recognizers.clear();
  }

  @override
  Widget build(BuildContext context) {
    this.disposeRecognizers();
    final style = this.widget.style;
    Widget paragraph(List<md.Inline> inlines) =>
        Text.rich(TextSpan(style: style, children: this.spans(inlines, style)));

    // Each drawn display formula on a line of its own, centred, between the
    // runs of text around it.
    final lines = <Widget>[];
    var run = <md.Inline>[];
    void endRun() {
      final inlines = _trimBreaks(run);
      if (inlines.isNotEmpty) lines.add(paragraph(inlines));
      run = [];
    }

    for (final inline in this.widget.inlines) {
      final drawn = switch (inline) {
        md.MathInline(:final text, display: true) => drawnMath(
          text,
          display: true,
          style: style,
        ),
        _ => null,
      };
      if (drawn == null) {
        run.add(inline);
        continue;
      }
      endRun();
      lines.add(
        Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.s200),
          child: Center(child: SidewaysScroll(child: drawn)),
        ),
      );
    }
    if (lines.isEmpty) return paragraph(run);
    endRun();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: lines,
    );
  }

  /// The spans of `inlines`, in a link if `link`. Flutter hit tests only the
  /// span under the pointer, not its parents, so each of a link's spans
  /// takes the link's recognizer.
  List<InlineSpan> spans(
    List<md.Inline> inlines,
    TextStyle style, [
    TapGestureRecognizer? link,
  ]) => [
    for (final (i, inline) in inlines.indexed) ...[
      // A comma between adjacent references, so that 1 and 3 don't read 13.
      if (inline is md.FootnoteRefInline &&
          i > 0 &&
          inlines[i - 1] is md.FootnoteRefInline)
        const TextSpan(
          text: ",",
          style: TextStyle(fontFeatures: [FontFeature.superscripts()]),
        ),
      this.span(inline, style, link),
    ],
  ];

  InlineSpan span(
    md.Inline inline,
    TextStyle style,
    TapGestureRecognizer? link,
  ) {
    final m = this.widget.markdown;
    TextSpan leaf(String text, [TextStyle? style]) => TextSpan(
      text: text,
      style: style,
      recognizer: link,
      mouseCursor: link == null ? MouseCursor.defer : SystemMouseCursors.click,
    );
    return switch (inline) {
      md.TextInline(:final text) => leaf(text),
      md.CodeInline(:final text) => leaf(
        text,
        m.code.copyWith(
          color: style.color,
          fontSize: (style.fontSize ?? Fonts.size250) - 1.5,
          backgroundColor: m.palette.sunken,
        ),
      ),
      // Shrunk to fit if wider than a line; as written if it isn't drawn.
      md.MathInline(:final text, :final display) => switch (drawnMath(
        text,
        display: display,
        style: style,
      )) {
        final drawn? => WidgetSpan(
          alignment: PlaceholderAlignment.baseline,
          baseline: TextBaseline.alphabetic,
          child: FittedBox(fit: BoxFit.scaleDown, child: drawn),
        ),
        null => leaf(
          display ? "\n$text\n" : text,
          m.code.copyWith(color: style.color, fontStyle: FontStyle.italic),
        ),
      },
      md.EmphasisInline(:final inlines) => TextSpan(
        style: const TextStyle(fontStyle: FontStyle.italic),
        children: this.spans(inlines, style, link),
      ),
      md.StrongInline(:final inlines) => TextSpan(
        style: TextStyle(fontVariations: [m.fonts.weightSemiBold]),
        children: this.spans(inlines, style, link),
      ),
      md.StrikethroughInline(:final inlines) => TextSpan(
        style: const TextStyle(decoration: TextDecoration.lineThrough),
        children: this.spans(inlines, style, link),
      ),
      md.LinkInline(:final url, :final inlines) => TextSpan(
        style: this.linkStyle,
        children: this.spans(
          inlines.isEmpty ? [md.TextInline(text: url)] : inlines,
          style,
          this.recognizer(() => openLink(url)),
        ),
      ),
      // In a link, or where files don't open, its text.
      md.FileInline(:final inlines) when link != null || this.onFile == null =>
        TextSpan(children: this.spans(inlines, style, link)),
      final md.FileInline file => this.fileLink(file, style),
      // A raised number, which opens its note's link if the note is only a
      // link, and else scrolls to the note. In a link, it opens the link.
      md.FootnoteRefInline(:final number, :final url) => TextSpan(
        text: "$number",
        semanticsLabel: "Footnote $number",
        style: TextStyle(
          color: link == null ? m.palette.link : null,
          fontFeatures: const [FontFeature.superscripts()],
        ),
        mouseCursor: SystemMouseCursors.click,
        recognizer:
            link ??
            this.recognizer(
              () => url != null ? openLink(url) : this.showNote(number),
            ),
      ),
      md.SoftBreakInline() => leaf(m.breaks ? "\n" : " "),
      md.HardBreakInline() => leaf("\n"),
    };
  }

  TextStyle get linkStyle {
    final color = this.widget.markdown.palette.link;
    return TextStyle(
      color: color,
      decoration: TextDecoration.underline,
      decorationColor: color.withValues(alpha: 0.5),
    );
  }

  /// The markdown's [Markdown.onFile], read as it is now: a block that
  /// didn't change keeps its widgets.
  OpenFile? get onFile =>
      this.context.findAncestorWidgetOfExactType<Markdown>()?.onFile;

  /// The link to `file`: a file's or a folder's icon, then its label, or its
  /// path if it has none.
  InlineSpan fileLink(md.FileInline file, TextStyle style) {
    final md.FileInline(:path, :folder, :inlines) = file;
    final link = this.recognizer(
      () async => this.onFile?.call(path, folder: folder),
    );
    return TextSpan(
      children: [
        ...this.linkIcon(folder ? LxIcons.folder : LxIcons.file, style, link),
        TextSpan(
          style: this.linkStyle,
          children: this.spans(
            inlines.isEmpty ? [md.TextInline(text: path)] : inlines,
            style,
            link,
          ),
        ),
      ],
    );
  }

  /// `icon` before a link's label, and the gap between them, as text: a line
  /// may break beside a widget, but not within the word that the icon, a
  /// no-break space and the label's first word make.
  List<InlineSpan> linkIcon(
    IconData icon,
    TextStyle style,
    TapGestureRecognizer link,
  ) {
    final theme = IconTheme.of(this.context);
    final size = style.fontSize ?? Fonts.size250;
    // The glyph stands on the text's baseline, which is too high beside the
    // label. A span can't be lowered, but its shadow can, so that is what
    // shows.
    final drop = MediaQuery.textScalerOf(this.context).scale(size) * 0.12;
    return [
      _IconSpan(
        text: String.fromCharCode(icon.codePoint),
        // But for its colour and its shadow, as `Icon` styles its glyph.
        style: TextStyle(
          color: Colors.transparent,
          decoration: TextDecoration.none,
          fontFamily: icon.fontFamily,
          package: icon.fontPackage,
          fontSize: size,
          fontStyle: FontStyle.normal,
          fontVariations: [
            FontVariation("FILL", theme.fill ?? 0),
            FontVariation("wght", theme.weight ?? 400),
            FontVariation("GRAD", theme.grade ?? 0),
            FontVariation("opsz", theme.opticalSize ?? 48),
          ],
          height: 1,
          leadingDistribution: TextLeadingDistribution.even,
          letterSpacing: 0,
          shadows: [
            Shadow(
              color: this.widget.markdown.palette.link,
              offset: Offset(0, drop),
            ),
          ],
        ),
        recognizer: link,
        mouseCursor: SystemMouseCursors.click,
      ),
      _IconSpan(
        text: "\u202F",
        style: const TextStyle(decoration: TextDecoration.none),
        recognizer: link,
        mouseCursor: SystemMouseCursors.click,
      ),
    ];
  }

  TapGestureRecognizer recognizer(Future<void> Function() onTap) {
    final recognizer = TapGestureRecognizer()..onTap = () => unawaited(onTap());
    this.recognizers.add(recognizer);
    return recognizer;
  }

  /// Scrolls the footnote numbered `number` into view.
  Future<void> showNote(int number) async {
    final markdown = this.context.findAncestorStateOfType<_MarkdownState>();
    final note = markdown?.note(number).currentContext;
    if (note != null) await Scrollable.ensureVisible(note, alignment: 0.5);
  }
}

/// Text that draws an icon. A selection leaves it out, and a screen reader
/// doesn't read it or stop at it, as with a widget in the text.
class _IconSpan extends TextSpan {
  const _IconSpan({
    required String super.text,
    super.style,
    super.recognizer,
    super.mouseCursor,
  });

  @override
  void computeToPlainText(
    StringBuffer buffer, {
    bool includeSemanticsLabels = true,
    bool includePlaceholders = true,
  }) {
    if (!includePlaceholders) return;
    // As long as the text, so that offsets in the paragraph hold.
    for (var i = 0; i < this.text!.length; i++) {
      buffer.writeCharCode(PlaceholderSpan.placeholderCodeUnit);
    }
  }

  @override
  void computeSemanticsInformation(
    List<InlineSpanSemanticsInformation> collector, {
    Locale? inheritedLocale,
    bool inheritedSpellOut = false,
  }) => collector.add(
    // Without the recognizer, which would make it a link with no name.
    InlineSpanSemanticsInformation(this.text!, semanticsLabel: ""),
  );
}

/// `inlines` without the line breaks at their ends.
List<md.Inline> _trimBreaks(List<md.Inline> inlines) {
  bool isBreak(md.Inline inline) =>
      inline is md.SoftBreakInline || inline is md.HardBreakInline;
  final start = inlines.indexWhere((inline) => !isBreak(inline));
  if (start < 0) return const [];
  final end = inlines.lastIndexWhere((inline) => !isBreak(inline));
  return inlines.sublist(start, end + 1);
}

/// Opens `url` in the app that takes it, as the browser or the mail app.
Future<void> openLink(String url) async {
  final uri = Uri.tryParse(url);
  if (uri == null) return;
  await url_launcher.launchUrl(
    uri,
    mode: url_launcher.LaunchMode.externalApplication,
  );
}

/// `url`, if it is a web page's address that a link may go to: `http` or
/// `https`, with a host, and without userinfo or a `\` before its path.
/// Either makes a browser open a host other than the one it reads as, as
/// `https://bank.example@evil.example` opens `evil.example`. [openLink] hands
/// the text to the platform, whose parser isn't Dart's, and a browser's drops
/// tabs and line breaks first. So an address holding a control character or
/// a space doesn't link at all. The core's `safe_url` applies the same rule
/// to a reply's links.
String? pageLink(String url) {
  if (RegExp(r"[\x00-\x20]").hasMatch(url)) return null;
  final uri = Uri.tryParse(url);
  if (uri == null || !(uri.isScheme("http") || uri.isScheme("https"))) {
    return null;
  }
  if (uri.host.isEmpty || uri.userInfo.isNotEmpty) return null;
  final rest = url.substring(url.indexOf(":") + 1);
  final authority = rest.replaceFirst(RegExp(r"^[/\\]+"), "");
  return RegExp(r"^[^/?#]*[@\\]").hasMatch(authority) ? null : url;
}

class _Quote extends StatelessWidget {
  const _Quote({required this.blocks, required this.style, required this.path});

  final List<md.MdBlock> blocks;
  final MarkdownStyle style;

  /// As `_block`'s.
  final String path;

  @override
  Widget build(BuildContext context) {
    final p = this.style.palette;
    final quoted = MarkdownStyle(
      body: this.style.body.copyWith(color: p.fgSecondary),
      code: this.style.code.copyWith(color: p.fgSecondary),
      palette: p,
      fonts: this.style.fonts,
      codeColors: this.style.codeColors,
      breaks: this.style.breaks,
      roomyTables: this.style.roomyTables,
    );
    return Container(
      padding: const EdgeInsets.only(left: Space.s400),
      decoration: BoxDecoration(
        border: Border(left: BorderSide(color: p.border, width: 3)),
      ),
      child: _blocks(this.blocks, quoted, this.path),
    );
  }
}

class _List extends StatelessWidget {
  const _List({
    required this.start,
    required this.items,
    required this.style,
    required this.path,
    this.keys,
  });

  /// The first item's number, for an ordered list.
  final int? start;
  final List<md.ListItem> items;
  final MarkdownStyle style;

  /// As `_block`'s.
  final String path;

  /// The items' keys, if they have them.
  final List<Key>? keys;

  @override
  Widget build(BuildContext context) {
    final p = this.style.palette;
    final start = this.start;
    // Wide enough for the longest number.
    final markerWidth = start == null
        ? 20.0
        : 10.0 + 10.0 * "${start + this.items.length - 1}".length;

    Widget marker(int i, md.ListItem item) => switch (item.checked) {
      final bool checked => Icon(
        checked ? Icons.check_box_rounded : Icons.check_box_outline_blank,
        size: 18,
        color: checked ? p.foreground : p.fgSecondary,
      ),
      null when start != null => Text(
        "${start + i}.",
        style: this.style.body.copyWith(
          color: p.fgSecondary,
          fontFeatures: [Fonts.featTabularNumbers],
        ),
      ),
      null => Text("•", style: this.style.body.copyWith(color: p.fgSecondary)),
    };

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (i, item) in this.items.indexed)
          Padding(
            key: this.keys?[i],
            padding: EdgeInsets.only(top: i == 0 ? 0 : Space.s100),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                SizedBox(
                  width: markerWidth,
                  child: Padding(
                    padding: EdgeInsets.only(top: item.checked != null ? 3 : 0),
                    child: marker(i, item),
                  ),
                ),
                Expanded(
                  child: _blocks(item.blocks, this.style, "${this.path}.$i"),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

/// The footnotes' notes, as a numbered list under a thin rule, in smaller,
/// quieter text.
class _Footnotes extends StatelessWidget {
  const _Footnotes({
    required this.notes,
    required this.style,
    required this.path,
  });

  final List<List<md.MdBlock>> notes;
  final MarkdownStyle style;

  /// As `_block`'s.
  final String path;

  @override
  Widget build(BuildContext context) {
    final p = this.style.palette;
    final quiet = MarkdownStyle(
      body: this.style.body.copyWith(
        color: p.fgSecondary,
        fontSize: Fonts.size200,
      ),
      code: this.style.code.copyWith(color: p.fgSecondary),
      palette: p,
      fonts: this.style.fonts,
      codeColors: this.style.codeColors,
      breaks: this.style.breaks,
      roomyTables: this.style.roomyTables,
    );
    final markdown = context.findAncestorStateOfType<_MarkdownState>()!;
    return Container(
      padding: const EdgeInsets.only(top: Space.s300),
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: p.border)),
      ),
      child: _List(
        start: 1,
        items: [for (final note in this.notes) md.ListItem(blocks: note)],
        style: quiet,
        path: this.path,
        keys: [
          for (var number = 1; number <= this.notes.length; number++)
            markdown.note(number),
        ],
      ),
    );
  }
}

/// A code block: its language, Wrap and Copy buttons, and the code, which
/// scrolls sideways, faded where it is cut, until Wrap wraps it. Wrap, an
/// icon, shows only while a line is cut, or they wrap, which the block keeps
/// as [Markdown.blockKey] says. The code is in colour where its language is
/// known.
class CodeBlock extends StatelessWidget {
  const CodeBlock({
    super.key,
    required this.lang,
    required this.text,
    required this.path,
    this.colors,
  });

  final String? lang;
  final String text;

  /// Where it is in its markdown, as `_block`'s, by which it keeps whether
  /// it wraps.
  final String path;

  /// The tokens' colours, or null to show the code plain.
  final LxCodeColors? colors;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final code = this.text.endsWith("\n")
        ? this.text.substring(0, this.text.length - 1)
        : this.text;
    final colors = this.colors;
    final tokens = colors == null ? null : highlight(this.lang, code, colors);
    final blockKey = context
        .findAncestorWidgetOfExactType<Markdown>()
        ?.blockKey;
    return WrappableLines(
      storageId: blockKey == null ? null : (CodeBlock, blockKey, this.path),
      padding: const EdgeInsets.fromLTRB(Space.s300, 0, Space.s300, Space.s300),
      builder: (context, wrap, lines) => DecoratedBox(
        decoration: BoxDecoration(
          color: p.sunken,
          borderRadius: BorderRadius.circular(LxRadius.r300),
          border: Border.all(color: p.border),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(Space.s300, 2, 2, 0),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      this.lang ?? "",
                      style: context.fonts.fontUI.copyWith(
                        color: p.fgSecondary,
                        fontSize: Fonts.size100,
                      ),
                    ),
                  ),
                  if (wrap != null)
                    SelectionContainer.disabled(
                      child: WrapButton(wrap: wrap, color: p.fgSecondary),
                    ),
                  SelectionContainer.disabled(
                    child: TextButton.icon(
                      onPressed: () => copyText(context, code, what: "Code"),
                      style: TextButton.styleFrom(
                        foregroundColor: p.fgSecondary,
                        visualDensity: VisualDensity.compact,
                        textStyle: context.fonts.fontUI.copyWith(
                          fontSize: Fonts.size100,
                        ),
                      ),
                      icon: const Icon(LxIcons.copy, size: 14),
                      label: const Text("Copy"),
                    ),
                  ),
                ],
              ),
            ),
            lines,
          ],
        ),
      ),
      child: Text.rich(
        tokens ?? TextSpan(text: code),
        style: Fonts.fontMono.copyWith(color: p.foreground),
      ),
    );
  }
}

class _Table extends StatelessWidget {
  const _Table({
    required this.align,
    required this.head,
    required this.rows,
    required this.style,
  });

  final List<md.Align> align;
  final List<List<md.Inline>> head;
  final List<List<List<md.Inline>>> rows;
  final MarkdownStyle style;

  @override
  Widget build(BuildContext context) {
    final p = this.style.palette;
    // Rows may have fewer or more cells than the columns.
    final columns = [
      this.head.length,
      for (final row in this.rows) row.length,
    ].fold(0, (a, b) => a > b ? a : b);

    TextAlign textAlign(int column) =>
        switch (column < this.align.length ? this.align[column] : null) {
          md.Align.center => TextAlign.center,
          md.Align.right => TextAlign.right,
          _ => TextAlign.left,
        };

    Widget cell(List<List<md.Inline>> cells, int column, bool header) {
      final inlines = column < cells.length
          ? cells[column]
          : const <md.Inline>[];
      final style = header
          ? this.style.body.copyWith(
              fontVariations: [this.style.fonts.weightSemiBold],
            )
          : this.style.body;
      return Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: Space.s300,
          vertical: Space.s200,
        ),
        child: DefaultTextStyle.merge(
          textAlign: textAlign(column),
          child: _Inlines(inlines: inlines, style: style, markdown: this.style),
        ),
      );
    }

    return LayoutBuilder(
      builder: (context, constraints) => SidewaysScroll(
        child: _WidthAtLeastMin(
          width: constraints.maxWidth,
          child: Table(
            defaultColumnWidth: this.style.roomyTables
                ? _RoomyColumnWidth(constraints.maxWidth)
                : const _ColumnWidth(),
            border: TableBorder(
              horizontalInside: BorderSide(color: p.border),
              bottom: BorderSide(color: p.border),
              top: BorderSide(color: p.border),
            ),
            children: [
              TableRow(
                decoration: BoxDecoration(color: p.sunken),
                children: [
                  for (var column = 0; column < columns; column++)
                    cell(this.head, column, true),
                ],
              ),
              for (final row in this.rows)
                TableRow(
                  children: [
                    for (var column = 0; column < columns; column++)
                      cell(row, column, false),
                  ],
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// A table column as wide as its widest cell, and when the table must
/// narrow, as narrow as its longest word or a sensible minimum, so that its
/// cells wrap.
class _ColumnWidth extends TableColumnWidth {
  const _ColumnWidth();

  /// No column narrows past this, unless its cells are narrower still.
  static const double minimum = 80.0;

  @override
  double maxIntrinsicWidth(Iterable<RenderBox> cells, double containerWidth) =>
      cells.fold(
        0.0,
        (width, cell) =>
            math.max(width, cell.getMaxIntrinsicWidth(double.infinity)),
      );

  @override
  double minIntrinsicWidth(Iterable<RenderBox> cells, double containerWidth) {
    final longestWord = cells.fold(
      0.0,
      (width, cell) =>
          math.max(width, cell.getMinIntrinsicWidth(double.infinity)),
    );
    final natural = this.maxIntrinsicWidth(cells, containerWidth);
    return math.max(longestWord, math.min(natural, minimum));
  }
}

/// A table column as wide as its widest cell, up to [cap], past which its
/// cells wrap. It never narrows further.
class _RoomyColumnWidth extends IntrinsicColumnWidth {
  const _RoomyColumnWidth(this.view);

  /// The width of the sideways scroll that the table is in.
  final double view;

  /// A cell's text at most 320 wide, and its padding; and in a narrow view,
  /// no wider than shows between the fades of its two edges.
  double get cap => math.max(
    _ColumnWidth.minimum,
    math.min(320.0 + 2 * Space.s300, this.view - 2 * FadedEdgesState.fade),
  );

  @override
  double maxIntrinsicWidth(Iterable<RenderBox> cells, double containerWidth) =>
      math.min(super.maxIntrinsicWidth(cells, containerWidth), this.cap);

  @override
  double minIntrinsicWidth(Iterable<RenderBox> cells, double containerWidth) =>
      this.maxIntrinsicWidth(cells, containerWidth);
}

/// Lays its child out at most `width` wide, or at its minimum width if that
/// is wider. In a sideways scroll, a table thus fits the width there is by
/// wrapping, and scrolls only when it cannot.
class _WidthAtLeastMin extends SingleChildRenderObjectWidget {
  const _WidthAtLeastMin({required this.width, super.child});

  final double width;

  @override
  _RenderWidthAtLeastMin createRenderObject(BuildContext context) =>
      _RenderWidthAtLeastMin(this.width);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderWidthAtLeastMin renderObject,
  ) => renderObject.width = this.width;
}

class _RenderWidthAtLeastMin extends RenderProxyBox {
  _RenderWidthAtLeastMin(this._width);

  double _width;
  set width(double width) {
    if (width == this._width) return;
    this._width = width;
    this.markNeedsLayout();
  }

  @override
  void performLayout() {
    final child = this.child!;
    final min = child.getMinIntrinsicWidth(double.infinity);
    child.layout(
      BoxConstraints(maxWidth: math.max(this._width, min)),
      parentUsesSize: true,
    );
    this.size = this.constraints.constrain(child.size);
  }
}

/// Markdown blocks back as markdown text, for copying.
String markdownText(List<md.MdBlock> blocks) =>
    blocks.map(_blockText).join("\n\n");

String _blockText(md.MdBlock block) => switch (block) {
  md.ParagraphMdBlock(:final inlines) => inlineText(inlines),
  md.HeadingMdBlock(:final level, :final inlines) =>
    "${"#" * level} ${inlineText(inlines)}",
  md.QuoteMdBlock(:final blocks) => markdownText(
    blocks,
  ).split("\n").map((line) => "> $line").join("\n"),
  md.ListMdBlock(:final start, :final items) => [
    for (final (i, item) in items.indexed)
      _itemText(
        start == null ? "-" : "${start + i}.",
        item.checked,
        markdownText(item.blocks),
      ),
  ].join("\n"),
  md.CodeMdBlock(:final lang, :final text) =>
    "```${lang ?? ""}\n${text.endsWith("\n") ? text : "$text\n"}```",
  md.TableMdBlock(:final head, :final rows) => [
    "| ${head.map(inlineText).join(" | ")} |",
    "|${List.filled(head.length, " --- |").join()}",
    for (final row in rows) "| ${row.map(inlineText).join(" | ")} |",
  ].join("\n"),
  md.RuleMdBlock() => "---",
  md.FootnotesMdBlock(:final notes) => [
    for (final (i, note) in notes.indexed)
      "[^${i + 1}]: ${note.map(_blockText).join(" ")}",
  ].join("\n"),
};

String _itemText(String marker, bool? checked, String text) {
  final box = switch (checked) {
    true => "[x] ",
    false => "[ ] ",
    null => "",
  };
  final indent = " " * (marker.length + 1);
  final lines = text.split("\n");
  return [
    "$marker $box${lines.first}",
    for (final line in lines.skip(1)) line.isEmpty ? "" : "$indent$line",
  ].join("\n");
}

/// Inlines back as markdown text, with `\`, `[` and `]` escaped in their text
/// if they are a link's.
String inlineText(List<md.Inline> inlines, {bool linked = false}) {
  String within(List<md.Inline> inlines) => inlineText(inlines, linked: linked);
  return inlines
      .map(
        (inline) => switch (inline) {
          md.TextInline(:final text) =>
            linked ? text.replaceAllMapped(_linkTextEscaped, _escape) : text,
          md.CodeInline(:final text) => "`$text`",
          md.MathInline(:final text, :final display) => mathText(
            text,
            display: display,
          ),
          md.EmphasisInline(:final inlines) => "*${within(inlines)}*",
          md.StrongInline(:final inlines) => "**${within(inlines)}**",
          md.StrikethroughInline(:final inlines) => "~~${within(inlines)}~~",
          md.LinkInline(:final url, :final inlines) => _linkText(url, inlines),
          md.FileInline(:final path, :final folder, :final inlines) =>
            _fileText(path, inlines, folder: folder),
          md.FootnoteRefInline(:final number) => "[^$number]",
          md.SoftBreakInline() => "\n",
          md.HardBreakInline() => "  \n",
        },
      )
      .join();
}

final _linkTextEscaped = RegExp(r"[\\\[\]]");
String _escape(Match match) => "\\${match[0]}";

/// A URL that the core links when bare in text, and takes whole: `http` or
/// `https`, a host, no `<`, and no punctuation at its end.
final _bareUrl = RegExp(
  r"^https?://[\p{L}\p{N}][^<]*(?<![?!.,:*_~])$",
  unicode: true,
);

/// A link as markdown that parses back to it: bare if its text is its URL and
/// the core links that bare, else as [_linkTo] writes it.
String _linkText(String url, List<md.Inline> inlines) {
  final text = inlineText(inlines);
  final bare = _standsBare(url) && _bareUrl.hasMatch(url);
  return bare && (text.isEmpty || text == url) ? url : _linkTo(url, inlines);
}

/// A link to a file as markdown that parses back to it: to its path, which
/// says where the file is once the text is outside the app. A folder's ends
/// in the `/` that says it is one, and a `%` that would begin an escape is
/// escaped, as the core decodes a path's.
String _fileText(String path, List<md.Inline> inlines, {required bool folder}) {
  final whole = folder && path != "~" && path != "/" ? "$path/" : path;
  final escape = RegExp("%(?=[0-9a-f]{2})", caseSensitive: false);
  return _linkTo(whole.replaceAll(escape, "%25"), inlines);
}

/// `[text](dest)`, where the text is that of `inlines`, with `\`, `[` and `]`
/// escaped. A destination that can't stand bare there is in `<>`, with its
/// `\`, `<` and `>` escaped and a line break percent-encoded, as neither form
/// holds one.
String _linkTo(String dest, List<md.Inline> inlines) {
  final angled = dest
      .replaceAllMapped(RegExp(r"[\\<>]"), _escape)
      .replaceAllMapped(RegExp("[\r\n]"), (m) => Uri.encodeComponent(m[0]!));
  final shown = _standsBare(dest) ? dest : "<$angled>";
  return "[${inlineText(inlines, linked: true)}]($shown)";
}

/// Whether `url` can stand bare as a link's destination: it has no space,
/// control character or `\`, doesn't begin with `<`, and its parentheses pair.
bool _standsBare(String url) {
  final unfit = RegExp(r"[\s\p{Cc}\\]", unicode: true);
  if (url.isEmpty || url.startsWith("<") || unfit.hasMatch(url)) return false;
  var depth = 0;
  for (final c in url.split("")) {
    if (c == "(") depth++;
    if (c == ")" && --depth < 0) return false;
  }
  return depth == 0;
}
