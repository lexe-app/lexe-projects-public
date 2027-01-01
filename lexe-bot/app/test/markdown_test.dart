import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Align,
        CodeInline,
        CodeMdBlock,
        EmphasisInline,
        FileInline,
        FootnoteRefInline,
        FootnotesMdBlock,
        HardBreakInline,
        HeadingMdBlock,
        Inline,
        LinkInline,
        ListItem,
        ListMdBlock,
        MathInline,
        MdBlock,
        ParagraphMdBlock,
        QuoteMdBlock,
        RuleMdBlock,
        SoftBreakInline,
        StrikethroughInline,
        StrongInline,
        TableMdBlock,
        TextInline;
import 'package:flutter/gestures.dart'
    show PointerDeviceKind, TapGestureRecognizer;
import 'package:flutter/material.dart' hide Align;
import 'package:flutter/rendering.dart'
    show PlaceholderSpan, RenderParagraph, SelectedContent, SemanticsNode;
import 'package:flutter_math_fork/flutter_math.dart' show Math;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/pace.dart' show paceFloor, paceHold;
import 'package:lexe_bot/style.dart' show Fonts, LxCodeColors, LxTheme;
import 'package:lexe_bot/widget/components.dart'
    show FadedEdges, FadedEdgesState, SidewaysScroll;
import 'package:lexe_bot/widget/highlight.dart' show maxColoured;
import 'package:lexe_bot/widget/markdown.dart'
    show CodeBlock, Markdown, OpenFile, PacedMarkdown, markdownText;
import 'package:lexe_bot/widget/math.dart' show drawnMath, maxTex;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fake_clock.dart' show FakeClock;
import 'fixtures.dart' show RecordingLauncher, copies;

Future<void> pumpMarkdown(
  WidgetTester tester,
  List<MdBlock> blocks, {
  double width = 800,
  bool streaming = false,
  bool breaks = false,
  bool dark = false,
  OpenFile? onFile,
}) => pumpIn(
  tester,
  Markdown(
    blocks: blocks,
    streaming: streaming,
    breaks: breaks,
    onFile: onFile,
  ),
  width: width,
  dark: dark,
);

/// `markdown`, `width` wide, in a page that scrolls.
Future<void> pumpIn(
  WidgetTester tester,
  Widget markdown, {
  double width = 800,
  bool dark = false,
}) => tester.pumpWidget(
  MaterialApp(
    theme: dark ? LxTheme.dark() : LxTheme.light(),
    home: Scaffold(
      body: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: width,
            child: SingleChildScrollView(child: markdown),
          ),
        ],
      ),
    ),
  ),
);

/// The sideways scroll around a table or code block.
ScrollPosition sideways(WidgetTester tester) => tester
    .state<ScrollableState>(
      find
          .descendant(
            of: find.byType(SidewaysScroll),
            matching: find.byType(Scrollable),
          )
          .first,
    )
    .position;

/// A table of `columns` columns, with a row of `cell` in each.
MdBlock table(int columns, String cell) => TableMdBlock(
  align: List.filled(columns, Align.left),
  head: [
    for (var i = 0; i < columns; i++) [TextInline(text: "Column $i")],
  ],
  rows: [
    [
      for (var i = 0; i < columns; i++) [TextInline(text: cell)],
    ],
  ],
);

/// Every span of the paragraph whose text contains `text`, parents first.
List<InlineSpan> spansOf(WidgetTester tester, String text) {
  final paragraph = tester.widget<RichText>(
    find.byWidgetPredicate(
      (widget) =>
          widget is RichText && widget.text.toPlainText().contains(text),
    ),
  );
  final spans = <InlineSpan>[];
  void walk(InlineSpan span) {
    spans.add(span);
    span.visitDirectChildren((child) {
      walk(child);
      return true;
    });
  }

  walk(paragraph.text);
  return spans;
}

/// The style of the span whose own text is `text`, merged with its parents'.
TextStyle styleOf(WidgetTester tester, String text) {
  final paragraph = tester.widget<RichText>(
    find.byWidgetPredicate(
      (widget) =>
          widget is RichText && widget.text.toPlainText().contains(text),
    ),
  );
  TextStyle? found;
  void walk(InlineSpan span, TextStyle style) {
    final merged = style.merge(span.style);
    if (span is TextSpan) {
      if (span.text == text) found = merged;
      for (final child in span.children ?? const <InlineSpan>[]) {
        walk(child, merged);
      }
    }
  }

  walk(paragraph.text, const TextStyle());
  return found!;
}

/// A paragraph citing two notes, `filler` paragraphs, then the notes: the
/// first only a link, the second prose.
List<MdBlock> cited({int filler = 0}) => [
  const ParagraphMdBlock(
    inlines: [
      TextInline(text: "Mild"),
      FootnoteRefInline(number: 1, url: "https://a.example/page"),
      TextInline(text: " and dry"),
      FootnoteRefInline(number: 2),
    ],
  ),
  for (var i = 0; i < filler; i++)
    const ParagraphMdBlock(inlines: [TextInline(text: "Filler")]),
  const FootnotesMdBlock(
    notes: [
      [
        ParagraphMdBlock(
          inlines: [
            LinkInline(
              url: "https://a.example/page",
              inlines: [TextInline(text: "a.example/page")],
            ),
          ],
        ),
      ],
      [
        ParagraphMdBlock(
          inlines: [
            TextInline(text: "Counted in "),
            LinkInline(
              url: "https://b.example",
              inlines: [TextInline(text: "the normals")],
            ),
          ],
        ),
      ],
    ],
  ),
];

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  testWidgets("renders each inline", (tester) async {
    await pumpMarkdown(tester, const [
      ParagraphMdBlock(
        inlines: [
          TextInline(text: "plain "),
          CodeInline(text: "code"),
          TextInline(text: " "),
          MathInline(text: "x^2", display: false),
          EmphasisInline(inlines: [TextInline(text: "em")]),
          StrongInline(inlines: [TextInline(text: "strong")]),
          StrikethroughInline(inlines: [TextInline(text: "struck")]),
          SoftBreakInline(),
          LinkInline(
            url: "https://lexe.app",
            inlines: [TextInline(text: "a link")],
          ),
          HardBreakInline(),
          TextInline(text: "next line"),
        ],
      ),
    ]);

    // The formula is drawn in its own widget, in the text's place.
    expect(
      find.text(
        "plain code \uFFFCemstrongstruck a link\nnext line",
        findRichText: true,
      ),
      findsOneWidget,
    );
    expect(find.byType(Math), findsOneWidget);
    expect(styleOf(tester, "code").backgroundColor, isNotNull);
    expect(styleOf(tester, "em").fontStyle, FontStyle.italic);
    expect(styleOf(tester, "strong").fontVariations, [
      Fonts.of(Brightness.light).weightSemiBold,
    ]);
    expect(styleOf(tester, "struck").decoration, TextDecoration.lineThrough);
    expect(styleOf(tester, "a link").decoration, TextDecoration.underline);
    final link = spansOf(
      tester,
      "a link",
    ).whereType<TextSpan>().firstWhere((span) => span.recognizer != null);
    expect(link.recognizer, isA<TapGestureRecognizer>());
  });

  group("a line break in a paragraph's source", () {
    const counted = [
      ParagraphMdBlock(
        inlines: [
          TextInline(text: "1"),
          SoftBreakInline(),
          TextInline(text: "2"),
          SoftBreakInline(),
          TextInline(text: "3"),
        ],
      ),
    ];

    testWidgets("is a line break in a chat, and a space in a file", (
      tester,
    ) async {
      await pumpMarkdown(tester, counted);
      final file = find.text("1 2 3", findRichText: true);
      expect(file, findsOneWidget);
      final line = tester.getSize(file).height;

      await pumpMarkdown(tester, counted, breaks: true);
      final chat = find.text("1\n2\n3", findRichText: true);
      expect(chat, findsOneWidget);
      expect(
        tester.getSize(chat).height,
        moreOrLessEquals(3 * line, epsilon: 1),
      );
    });

    // A heading of two lines, as `First⏎second⏎===` is. A table's cell is on
    // one line of its source, so it has no line break to draw.
    testWidgets("is a line break in a chat's heading, a space in a file's", (
      tester,
    ) async {
      const titled = [
        HeadingMdBlock(
          level: 1,
          inlines: [
            TextInline(text: "First"),
            SoftBreakInline(),
            TextInline(text: "second"),
          ],
        ),
      ];
      await pumpMarkdown(tester, titled);
      final file = find.text("First second", findRichText: true);
      expect(file, findsOneWidget);
      final line = tester.getSize(file).height;

      await pumpMarkdown(tester, titled, breaks: true);
      final chat = find.text("First\nsecond", findRichText: true);
      expect(chat, findsOneWidget);
      expect(
        tester.getSize(chat).height,
        moreOrLessEquals(2 * line, epsilon: 1),
      );
    });

    testWidgets("a hard break breaks in both", (tester) async {
      const broken = [
        ParagraphMdBlock(
          inlines: [
            TextInline(text: "a"),
            HardBreakInline(),
            TextInline(text: "b"),
          ],
        ),
      ];
      for (final breaks in [false, true]) {
        await pumpMarkdown(tester, broken, breaks: breaks);
        expect(find.text("a\nb", findRichText: true), findsOneWidget);
      }
    });

    testWidgets("copies as written", (tester) async {
      SelectedContent? selected;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: SelectionArea(
              onSelectionChanged: (content) => selected = content,
              child: const Markdown(blocks: counted, breaks: true),
            ),
          ),
        ),
      );
      final markdown = tester.getRect(find.byType(Markdown));
      final gesture = await tester.startGesture(
        markdown.topLeft,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump();
      await gesture.moveTo(markdown.bottomRight - const Offset(1, 1));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(selected?.plainText, "1\n2\n3");
      expect(markdownText(counted), "1\n2\n3");
    });
  });

  testWidgets("opens a link when its text is tapped", (tester) async {
    await pumpMarkdown(tester, const [
      ParagraphMdBlock(
        inlines: [
          TextInline(text: "See "),
          LinkInline(
            url: "https://lexe.app",
            inlines: [
              StrongInline(inlines: [TextInline(text: "the site")]),
            ],
          ),
        ],
      ),
    ]);
    await tester.tapOnText(find.textRange.ofSubstring("the site"));
    expect(launcher.opened, ["https://lexe.app"]);
  });

  group("a link to a file on the computer", () {
    const linked = [
      ParagraphMdBlock(
        inlines: [
          TextInline(text: "Saved to "),
          FileInline(
            path: "~/notes/trip.md",
            folder: false,
            inlines: [TextInline(text: "trip.md")],
          ),
          TextInline(text: " in "),
          FileInline(
            path: "~/notes",
            folder: true,
            inlines: [TextInline(text: "notes")],
          ),
        ],
      ),
    ];

    final opened = <(String, bool)>[];
    setUp(opened.clear);
    void open(String path, {bool folder = false}) => opened.add((path, folder));

    /// What stands for an icon in a paragraph's plain text.
    final placeholder = String.fromCharCode(
      PlaceholderSpan.placeholderCodeUnit,
    );

    /// Where the first icon after `before` is drawn, in the paragraph that
    /// holds both, and where `label` starts.
    (Rect, Rect) iconAndLabel(
      WidgetTester tester,
      String before,
      String label,
    ) {
      final paragraph = tester.renderObject<RenderParagraph>(
        find.textContaining(label, findRichText: true),
      );
      final text = paragraph.text.toPlainText(includeSemanticsLabels: false);
      Rect at(int offset) => paragraph
          .getBoxesForSelection(
            TextSelection(baseOffset: offset, extentOffset: offset + 1),
          )
          .first
          .toRect()
          .shift(paragraph.localToGlobal(Offset.zero));
      final icon = text.indexOf(placeholder, text.indexOf(before));
      return (at(icon), at(text.indexOf(label)));
    }

    testWidgets("opens the file, or the folder, by its label or icon", (
      tester,
    ) async {
      await pumpMarkdown(tester, linked, onFile: open);
      await tester.tapOnText(find.textRange.ofSubstring("trip.md"));
      await tester.tapOnText(find.textRange.ofSubstring("notes"));
      final (fileIcon, _) = iconAndLabel(tester, "Saved to", "trip.md");
      await tester.tapAt(fileIcon.center);
      final (folderIcon, _) = iconAndLabel(tester, " in ", "notes");
      await tester.tapAt(folderIcon.center);
      const file = ("~/notes/trip.md", false);
      const folder = ("~/notes", true);
      expect(opened, [file, folder, file, folder]);
      expect(launcher.opened, isEmpty);
    });

    testWidgets("is its label's text where files don't open, or in a link", (
      tester,
    ) async {
      await pumpMarkdown(tester, linked);
      // The whole text, so without an icon.
      final text = find.text("Saved to trip.md in notes", findRichText: true);
      expect(text, findsOneWidget);

      const nested = [
        ParagraphMdBlock(
          inlines: [
            LinkInline(
              url: "https://lexe.app",
              inlines: [
                FileInline(
                  path: "~/a.md",
                  folder: false,
                  inlines: [TextInline(text: "the site")],
                ),
              ],
            ),
          ],
        ),
      ];
      await pumpMarkdown(tester, nested, onFile: open);
      expect(find.text("the site", findRichText: true), findsOneWidget);
      await tester.tapOnText(find.textRange.ofSubstring("the site"));
      expect(launcher.opened, ["https://lexe.app"]);
      expect(opened, isEmpty);
    });

    testWidgets("keeps its icon on its label's line", (tester) async {
      var wrapped = 0;
      for (var width = 130.0; width <= 400; width += 5) {
        await pumpMarkdown(tester, linked, width: width, onFile: open);
        final (icon, label) = iconAndLabel(tester, "Saved to", "trip.md");
        expect(
          (icon.center.dy - label.center.dy).abs(),
          lessThan(Fonts.size250 / 2),
          reason: "$width wide",
        );
        final start = tester.getTopLeft(find.byType(Markdown));
        if (icon.top > start.dy + Fonts.size250) wrapped += 1;
      }
      // At some widths, the link went to the next line whole.
      expect(wrapped, greaterThan(0));
    });

    testWidgets("reads as its label, without its icon", (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpMarkdown(tester, linked, onFile: open);
      final read = <(String, bool)>[];
      bool visit(SemanticsNode node) {
        final data = node.getSemanticsData();
        if (data.label.isNotEmpty || data.flagsCollection.isLink) {
          read.add((data.label, data.flagsCollection.isLink));
        }
        node.visitChildren(visit);
        return true;
      }

      visit(tester.getSemantics(find.byType(Markdown)));
      expect(read, [
        ("Saved to ", false),
        ("trip.md", true),
        (" in ", false),
        ("notes", true),
      ]);
      semantics.dispose();
    });

    testWidgets("is selected as its label, without its icon", (tester) async {
      SelectedContent? selected;
      await pumpIn(
        tester,
        SelectionArea(
          onSelectionChanged: (content) => selected = content,
          child: Markdown(blocks: linked, onFile: open),
        ),
      );
      final markdown = tester.getRect(find.byType(Markdown));
      final gesture = await tester.startGesture(
        markdown.topLeft,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump();
      await gesture.moveTo(markdown.bottomRight - const Offset(1, 1));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(selected?.plainText, "Saved to trip.md in notes");
    });

    testWidgets("shows its path without a label", (tester) async {
      const bare = [
        ParagraphMdBlock(
          inlines: [
            FileInline(path: "~/out/chart.png", folder: false, inlines: []),
          ],
        ),
      ];
      await pumpMarkdown(tester, bare, onFile: open);
      expect(
        find.textContaining("~/out/chart.png", findRichText: true),
        findsOneWidget,
      );
    });

    test("copies as a link to its path, which parses back to it", () {
      expect(
        markdownText(linked),
        "Saved to [trip.md](~/notes/trip.md) in [notes](~/notes/)",
      );
      String copied(String path, {bool folder = false}) => markdownText([
        ParagraphMdBlock(
          inlines: [
            FileInline(
              path: path,
              folder: folder,
              inlines: const [TextInline(text: "it")],
            ),
          ],
        ),
      ]);
      expect(copied("~", folder: true), "[it](~)");
      expect(copied("/", folder: true), "[it](/)");
      expect(copied("~/My notes/a.md"), "[it](<~/My notes/a.md>)");
      // Only a `%` that the core would decode with what follows it.
      expect(copied("~/100%.md"), "[it](~/100%.md)");
      expect(copied("~/a%20b.md"), "[it](~/a%2520b.md)");
    });
  });

  testWidgets("wraps a long URL at a phone's width", (tester) async {
    const url =
        "https://www.ipma.pt/en/oclima/normais.clima/1991-2020/lisboa/"
        "monthly-normals.html";
    await pumpMarkdown(tester, const [
      ParagraphMdBlock(
        inlines: [
          LinkInline(
            url: url,
            inlines: [TextInline(text: url)],
          ),
        ],
      ),
    ], width: 390);

    final link = find.textContaining("ipma", findRichText: true);
    expect(tester.getSize(link).width, lessThanOrEqualTo(390));
    final lineHeight =
        Fonts.of(Brightness.light).fontBody.fontSize! *
        Fonts.of(Brightness.light).fontBody.height!;
    expect(tester.getSize(link).height, greaterThan(lineHeight * 1.5));
  });

  group("footnotes", () {
    /// The reference numbered `number`, in the paragraph that cites.
    FinderBase<TextRangeContext> reference(int number) =>
        find.textRange.ofSubstring(
          "$number",
          descendentOf: find.textContaining("Mild", findRichText: true),
        );

    testWidgets("shows a reference as a raised number", (tester) async {
      await pumpMarkdown(tester, cited());
      final number = spansOf(
        tester,
        "Mild",
      ).whereType<TextSpan>().firstWhere((span) => span.text == "2");
      expect(number.style!.fontFeatures, [const FontFeature.superscripts()]);
      expect(number.semanticsLabel, "Footnote 2");
    });

    testWidgets("puts a comma between adjacent references", (tester) async {
      await pumpMarkdown(tester, const [
        ParagraphMdBlock(
          inlines: [
            TextInline(text: "Wet"),
            FootnoteRefInline(number: 1),
            FootnoteRefInline(number: 3),
          ],
        ),
      ]);
      final paragraph = tester.widget<RichText>(
        find.textContaining("Wet", findRichText: true),
      );
      expect(
        paragraph.text.toPlainText(includeSemanticsLabels: false),
        "Wet1,3",
      );
    });

    testWidgets("lists the notes after the text, numbered and smaller", (
      tester,
    ) async {
      await pumpMarkdown(tester, cited());
      final citing = find.textContaining("Mild", findRichText: true);
      final note = find.text("Counted in the normals", findRichText: true);
      expect(find.text("1."), findsOneWidget);
      expect(find.text("2."), findsOneWidget);
      expect(
        tester.getTopLeft(note).dy,
        greaterThan(tester.getBottomLeft(citing).dy),
      );
      expect(
        styleOf(tester, "Counted in ").fontSize,
        lessThan(styleOf(tester, "Mild").fontSize!),
      );
    });

    testWidgets("a link's reference opens the link", (tester) async {
      await pumpMarkdown(tester, cited());
      await tester.tapOnText(reference(1));
      expect(launcher.opened, ["https://a.example/page"]);
    });

    testWidgets("a prose note's reference scrolls to the note", (tester) async {
      await pumpMarkdown(tester, cited(filler: 60));
      final note = find.textContaining("Counted in", findRichText: true);
      expect(tester.getTopLeft(note).dy, greaterThan(600));

      await tester.tapOnText(reference(2));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(note).dy, inInclusiveRange(0, 600));
      expect(launcher.opened, isEmpty);
    });
  });

  group("math", () {
    testWidgets("draws a formula inline, and display math on its own line", (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await pumpMarkdown(tester, const [
        ParagraphMdBlock(
          inlines: [
            TextInline(text: "If "),
            MathInline(text: "x^2", display: false),
            TextInline(text: " then"),
            SoftBreakInline(),
            MathInline(text: r"\frac{1}{2}", display: true),
            SoftBreakInline(),
            TextInline(text: "so"),
          ],
        ),
      ]);
      expect(find.byType(Math), findsNWidgets(2));
      expect(find.text("If \uFFFC then", findRichText: true), findsOneWidget);
      expect(find.text("so", findRichText: true), findsOneWidget);
      final display = find.descendant(
        of: find.byType(SidewaysScroll),
        matching: find.byType(Math),
      );
      expect(display, findsOneWidget);
      // Centred, on a line of its own.
      final line = tester.getRect(find.byType(Markdown));
      expect(tester.getCenter(display).dx, closeTo(line.center.dx, 1));
      expect(
        tester.getTopLeft(display).dy,
        greaterThan(
          tester
              .getBottomLeft(find.text("If \uFFFC then", findRichText: true))
              .dy,
        ),
      );
      // Read out as its TeX.
      expect(find.bySemanticsLabel("x^2"), findsOneWidget);
      expect(find.bySemanticsLabel(r"\frac{1}{2}"), findsOneWidget);
      semantics.dispose();
    });

    testWidgets("draws in the text's colour, light or dark", (tester) async {
      final colors = <Color?>{};
      for (final dark in [false, true]) {
        await pumpMarkdown(tester, const [
          ParagraphMdBlock(
            inlines: [
              TextInline(text: "a "),
              MathInline(text: "x", display: false),
            ],
          ),
        ], dark: dark);
        // The theme changes over an animation.
        await tester.pumpAndSettle();
        final color = tester.widget<Math>(find.byType(Math)).textStyle?.color;
        expect(color, styleOf(tester, "a ").color);
        colors.add(color);
      }
      expect(colors, hasLength(2));
    });

    testWidgets("leaves as its source a formula it refuses", (tester) async {
      final refused = [
        r"\href{https://evil.example}{x}",
        r"\frac{1",
        "x % a comment hiding the rest",
        r"\kern{-100em} x",
        r"\raisebox{200em}{x}",
        r"\rule{1em}{200em}",
        "x" * (maxTex + 1),
      ];
      await pumpMarkdown(tester, [
        for (final tex in refused)
          ParagraphMdBlock(inlines: [MathInline(text: tex, display: false)]),
        const ParagraphMdBlock(
          inlines: [
            MathInline(text: r"\href{https://a.example}{y}", display: true),
          ],
        ),
      ]);
      expect(find.byType(Math), findsNothing);
      for (final tex in refused) {
        expect(styleOf(tester, tex).fontStyle, FontStyle.italic);
      }
      expect(
        find.text("\n\\href{https://a.example}{y}\n", findRichText: true),
        findsOneWidget,
      );
    });

    Widget? draw(String tex, {bool display = false}) =>
        drawnMath(tex, display: display, style: const TextStyle(fontSize: 16));

    test("draws a formula's colour commands, without the colour", () {
      // Drawn only if its tree sets no colour.
      for (final tex in [
        r"\textcolor{red}{x + y}^2",
        r"a \color{blue} b",
        r"\colorbox{red}{a b}",
        r"\fcolorbox{red}{blue}{a b}",
        r"\red{x}",
      ]) {
        expect(draw(tex), isNotNull, reason: tex);
      }
    });

    test("draws a length under 100em either way, and no longer", () {
      expect(draw(r"a \kern{99em} b"), isNotNull);
      expect(draw(r"a \kern{-99em} b"), isNotNull);
      expect(draw(r"a \kern{100em} b"), isNull);
      expect(draw(r"a \kern{-100em} b"), isNull);
    });

    test("keeps a display formula's drawing apart from an inline one's", () {
      // Inline TeX `$x`, which the parser refuses, and display TeX `x` once
      // shared a key, in either order.
      expect(draw("x_{key}", display: true), isNotNull);
      expect(draw(r"$x_{key}"), isNull);
      expect(draw(r"$y_{key}"), isNull);
      expect(draw("y_{key}", display: true), isNotNull);
    });

    test("leaves as its source a formula that defines a macro", () {
      for (final tex in [
        r"\newcommand{\a}{x}\a",
        r"\renewcommand{\frac}{x}\frac",
        r"\providecommand{\a}{x}\a",
        r"\def\a{x}\a",
        r"\@secondoftwo{x}{y}",
      ]) {
        expect(draw(tex), isNull, reason: tex);
      }
    });

    testWidgets("scrolls a wide display formula sideways, at a phone's width", (
      tester,
    ) async {
      final wide = List.filled(20, r"\frac{1}{n^2}").join(" + ");
      await pumpMarkdown(tester, [
        ParagraphMdBlock(inlines: [MathInline(text: wide, display: true)]),
        ParagraphMdBlock(inlines: [MathInline(text: wide, display: false)]),
      ], width: 320);
      expect(tester.takeException(), isNull);
      expect(sideways(tester).maxScrollExtent, greaterThan(0));
      // Inline, it shrinks to fit.
      expect(tester.getSize(find.byType(FittedBox)).width, lessThan(321));
    });

    testWidgets("keeps an unchanged block's formulas", (tester) async {
      const done = ParagraphMdBlock(
        inlines: [MathInline(text: "a", display: false)],
      );
      MdBlock growing(String text) =>
          ParagraphMdBlock(inlines: [TextInline(text: text)]);
      await pumpMarkdown(tester, [done, growing("b")], streaming: true);
      final first = tester.widget<Math>(find.byType(Math));
      await pumpMarkdown(tester, [done, growing("b c")], streaming: true);
      expect(tester.widget<Math>(find.byType(Math)), same(first));
    });

    testWidgets("copies a selection with each formula whole, as markdown", (
      tester,
    ) async {
      SelectedContent? selected;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: SelectionArea(
              onSelectionChanged: (content) => selected = content,
              child: const Markdown(
                blocks: [
                  ParagraphMdBlock(
                    inlines: [
                      TextInline(text: "If "),
                      MathInline(text: "x^2", display: false),
                      TextInline(text: " then"),
                      MathInline(text: r"\frac{1}{2}", display: true),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      final markdown = tester.getRect(find.byType(Markdown));
      final gesture = await tester.startGesture(
        markdown.topLeft,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump();
      await gesture.moveTo(markdown.bottomRight - const Offset(1, 1));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(selected?.plainText, r"If $x^2$ then$$\frac{1}{2}$$");
    });

    test("copies as markdown, between \$ or \$\$", () {
      expect(
        markdownText(const [
          ParagraphMdBlock(
            inlines: [
              TextInline(text: "If "),
              MathInline(text: " x^2 ", display: false),
              TextInline(text: " then"),
            ],
          ),
          ParagraphMdBlock(
            inlines: [MathInline(text: "\\frac{1}{2}\n", display: true)],
          ),
        ]),
        "If \$x^2\$ then\n\n\$\$\\frac{1}{2}\$\$",
      );
    });
  });

  testWidgets("renders headings as headers, larger by level", (tester) async {
    await pumpMarkdown(tester, [
      for (var level = 1; level <= 3; level++)
        HeadingMdBlock(
          level: level,
          inlines: [TextInline(text: "Heading $level")],
        ),
    ]);
    final sizes = [
      for (var level = 1; level <= 3; level++)
        styleOf(tester, "Heading $level").fontSize!,
    ];
    expect(sizes[0] > sizes[1] && sizes[1] > sizes[2], isTrue);
    final handle = tester.ensureSemantics();
    expect(
      tester.getSemantics(find.text("Heading 1", findRichText: true)),
      isSemantics(isHeader: true),
    );
    handle.dispose();
  });

  testWidgets("renders quotes, lists and task lists", (tester) async {
    await pumpMarkdown(tester, const [
      QuoteMdBlock(
        blocks: [
          ParagraphMdBlock(inlines: [TextInline(text: "quoted")]),
        ],
      ),
      ListMdBlock(
        items: [
          ListItem(
            blocks: [
              ParagraphMdBlock(inlines: [TextInline(text: "bullet")]),
            ],
          ),
        ],
      ),
      ListMdBlock(
        start: 3,
        items: [
          ListItem(
            blocks: [
              ParagraphMdBlock(inlines: [TextInline(text: "third")]),
            ],
          ),
          ListItem(
            blocks: [
              ParagraphMdBlock(inlines: [TextInline(text: "fourth")]),
            ],
          ),
        ],
      ),
      ListMdBlock(
        items: [
          ListItem(
            checked: true,
            blocks: [
              ParagraphMdBlock(inlines: [TextInline(text: "done")]),
            ],
          ),
          ListItem(
            checked: false,
            blocks: [
              ParagraphMdBlock(inlines: [TextInline(text: "to do")]),
            ],
          ),
        ],
      ),
    ]);

    expect(find.text("quoted", findRichText: true), findsOneWidget);
    expect(find.text("•"), findsOneWidget);
    expect(find.text("3."), findsOneWidget);
    expect(find.text("4."), findsOneWidget);
    expect(find.byIcon(Icons.check_box_rounded), findsOneWidget);
    expect(find.byIcon(Icons.check_box_outline_blank), findsOneWidget);
  });

  testWidgets("renders code blocks with their language and copy", (
    tester,
  ) async {
    await pumpMarkdown(tester, const [
      CodeMdBlock(lang: "rust", text: "fn main() {}\n"),
    ]);
    expect(find.text("rust"), findsOneWidget);
    expect(find.text("fn main() {}"), findsOneWidget);
    expect(find.widgetWithText(TextButton, "Copy"), findsOneWidget);
  });

  group("code in colour", () {
    /// The code of the `i`th code block.
    Text codeOf(WidgetTester tester, [int i = 0]) => tester.widget<Text>(
      find
          .descendant(
            of: find.byType(CodeBlock).at(i),
            matching: find.descendant(
              of: find.byType(SidewaysScroll),
              matching: find.byType(Text),
            ),
          )
          .first,
    );

    /// Each coloured token of a code block: its colour and its text.
    List<(Color?, String)> tokens(Text code) {
      final found = <(Color?, String)>[];
      void visit(InlineSpan span) => switch (span) {
        TextSpan(:final style?) => found.add((style.color, span.toPlainText())),
        TextSpan(:final children?) => children.forEach(visit),
        _ => null,
      };
      visit(code.textSpan!);
      return found;
    }

    testWidgets("colours a language it knows, by its name or an alias", (
      tester,
    ) async {
      const rust = 'fn main() {\n    let x = "hi"; // a comment\n}\n';
      await pumpMarkdown(tester, const [
        CodeMdBlock(lang: "rust", text: rust),
        CodeMdBlock(lang: "PY", text: "def f():\n    return 42\n"),
      ]);
      const c = LxCodeColors.light;
      expect(tokens(codeOf(tester)), [
        (c.keyword, "fn"),
        (c.title, "main"),
        (c.keyword, "let"),
        (c.name, "x"),
        (c.string, '"hi"'),
        (c.comment, "// a comment"),
      ]);
      expect(tokens(codeOf(tester, 1)), contains((c.number, "42")));
      // The text, the label and the copy button are as before.
      expect(codeOf(tester).textSpan!.toPlainText(), rust.trimRight());
      expect(find.text("rust"), findsOneWidget);
      expect(find.widgetWithText(TextButton, "Copy"), findsNWidgets(2));

      // In the dark theme's colours.
      await pumpMarkdown(tester, const [
        CodeMdBlock(lang: "rust", text: rust),
      ], dark: true);
      await tester.pumpAndSettle();
      expect(tokens(codeOf(tester)).first, (LxCodeColors.dark.keyword, "fn"));
    });

    testWidgets("keeps markup in a block as text", (tester) async {
      const html =
          '<script>alert(1)</script><img src=x onerror="alert(2)">'
          '<a href="javascript:alert(3)">x</a>';
      await pumpMarkdown(tester, const [CodeMdBlock(lang: "html", text: html)]);
      expect(codeOf(tester).textSpan!.toPlainText(), html);
      expect(tokens(codeOf(tester)), isNotEmpty);
    });

    testWidgets("leaves plain a language it doesn't know, none, or a long "
        "block", (tester) async {
      final long = "let x = 1;\n" * (maxColoured ~/ 10);
      await pumpMarkdown(tester, [
        const CodeMdBlock(lang: "klingon", text: "fn main() {}"),
        const CodeMdBlock(lang: null, text: "fn main() {}"),
        CodeMdBlock(lang: "rust", text: "${long}fn"),
      ]);
      expect(long.length + 2, greaterThan(maxColoured));
      for (final i in [0, 1, 2]) {
        expect(tokens(codeOf(tester, i)), isEmpty);
      }
      expect(codeOf(tester, 2).textSpan!.toPlainText(), "${long}fn");
    });

    testWidgets("colours a streaming reply's last block once it is done", (
      tester,
    ) async {
      const done = CodeMdBlock(lang: "rust", text: "fn one() {}");
      await pumpMarkdown(tester, const [
        done,
        CodeMdBlock(lang: "rust", text: "fn tw"),
      ], streaming: true);
      await pumpMarkdown(tester, const [
        done,
        CodeMdBlock(lang: "rust", text: "fn two() {}"),
      ], streaming: true);
      final first = codeOf(tester);
      expect(tokens(first), isNotEmpty);
      expect(tokens(codeOf(tester, 1)), isEmpty);

      await pumpMarkdown(tester, const [
        done,
        CodeMdBlock(lang: "rust", text: "fn two() {}"),
      ]);
      expect(codeOf(tester), same(first));
      expect(tokens(codeOf(tester, 1)), isNotEmpty);
    });

    group("through the pacer", () {
      const done = CodeMdBlock(lang: "rust", text: "fn one() {}");

      /// A reply whose last block is code `last`, paced on `clock`.
      Future<void> pumpPaced(
        WidgetTester tester,
        FakeClock clock,
        String last, {
        bool streaming = true,
      }) => pumpIn(
        tester,
        PacedMarkdown(
          blocks: [
            done,
            CodeMdBlock(lang: "rust", text: last),
          ],
          streaming: streaming,
          clock: clock,
        ),
      );

      /// The last code block's text, and whether it is coloured.
      (String, bool) last(WidgetTester tester) {
        final code = codeOf(tester, 1);
        return (code.textSpan!.toPlainText(), tokens(code).isNotEmpty);
      }

      testWidgets("shows a streaming reply's last code plain", (tester) async {
        final clock = FakeClock();
        await pumpPaced(tester, clock, "fn tw");
        expect(last(tester), ("fn tw", false));
        await pumpPaced(tester, clock, "fn two() {}");
        expect(last(tester), ("fn two() {}", false));
        expect(tokens(codeOf(tester)), isNotEmpty);
      });

      testWidgets("colours it as the stream ends", (tester) async {
        final clock = FakeClock();
        await pumpPaced(tester, clock, "fn two() {}");
        expect(last(tester), ("fn two() {}", false));
        await pumpPaced(tester, clock, "fn two() {}", streaming: false);
        expect(last(tester), ("fn two() {}", true));
      });

      testWidgets("draws a held draw plain, and the stream's end coloured "
          "at once", (tester) async {
        final clock = FakeClock();
        final cost = paceFloor * 2;
        await pumpPaced(tester, clock, "fn t");
        // The pacer's first draw, whose frame costs past the floor, holds
        // the next.
        await pumpPaced(tester, clock, "fn tw");
        clock.frame(cost);
        await pumpPaced(tester, clock, "fn two(");
        expect(last(tester), ("fn tw", false));
        clock.wait(cost * paceHold);
        await tester.pump();
        expect(last(tester), ("fn two(", false));

        clock.frame(cost);
        await pumpPaced(tester, clock, "fn two() {");
        expect(last(tester), ("fn two(", false));
        await pumpPaced(tester, clock, "fn two() {}", streaming: false);
        expect(last(tester), ("fn two() {}", true));
      });
    });
  });

  testWidgets("renders tables, ragged rows included", (tester) async {
    await pumpMarkdown(tester, const [
      TableMdBlock(
        align: [Align.left, Align.right],
        head: [
          [TextInline(text: "File")],
          [TextInline(text: "Size")],
        ],
        rows: [
          [
            [TextInline(text: "a.md")],
            [TextInline(text: "1 KB")],
          ],
          [
            [TextInline(text: "b.md")],
          ],
        ],
      ),
    ]);
    final table = tester.widget<Table>(find.byType(Table));
    expect(table.children.length, 3);
    expect(table.children.every((row) => row.children.length == 2), isTrue);
    expect(find.text("1 KB", findRichText: true), findsOneWidget);
  });

  testWidgets("fits a table to a narrow screen by wrapping its cells", (
    tester,
  ) async {
    await pumpMarkdown(tester, [
      table(2, "Many kitchens under one roof"),
    ], width: 360);
    await tester.pump();

    expect(tester.getSize(find.byType(Table)).width, lessThanOrEqualTo(360));
    expect(sideways(tester).maxScrollExtent, 0);
    expect(find.byType(ShaderMask), findsNothing);
    // A cell's text wraps onto more than one line.
    final cell = find.text("Many kitchens under one roof", findRichText: true);
    final lineHeight =
        Fonts.of(Brightness.light).fontBody.fontSize! *
        Fonts.of(Brightness.light).fontBody.height!;
    expect(tester.getSize(cell.first).height, greaterThan(lineHeight * 1.5));
  });

  testWidgets("scrolls a table that can't fit, faded at the cut edge", (
    tester,
  ) async {
    await pumpMarkdown(tester, [table(8, "cell")], width: 360);
    await tester.pump();

    expect(sideways(tester).maxScrollExtent, greaterThan(0));
    expect(find.byType(ShaderMask), findsOneWidget);
  });

  testWidgets("fades a wide code block's cut edge", (tester) async {
    await pumpMarkdown(tester, [
      CodeMdBlock(lang: "sh", text: "echo ${"wide " * 40}\n"),
    ], width: 360);
    await tester.pump();
    expect(sideways(tester).maxScrollExtent, greaterThan(0));
    expect(find.byType(ShaderMask), findsOneWidget);

    await pumpMarkdown(tester, const [
      CodeMdBlock(lang: "sh", text: "ls\n"),
    ], width: 360);
    await tester.pump();
    expect(find.byType(ShaderMask), findsNothing);
  });

  testWidgets("fades only a side with more to scroll to", (tester) async {
    await pumpMarkdown(tester, [
      CodeMdBlock(lang: "sh", text: "echo ${"wide " * 40}\n"),
    ], width: 360);
    await tester.pump();
    final fade = tester.state<FadedEdgesState>(find.byType(FadedEdges));
    final position = sideways(tester);
    (double, double) cuts() => (fade.cutStart, fade.cutEnd);
    expect(cuts(), (0.0, 1.0));

    position.jumpTo(position.maxScrollExtent / 2);
    await tester.pump();
    expect(cuts(), (1.0, 1.0));

    // Within a fade's length of the end, the end's fade is on its way out.
    position.jumpTo(position.maxScrollExtent - FadedEdgesState.fade / 2);
    await tester.pump();
    expect(cuts(), (1.0, 0.5));

    position.jumpTo(position.maxScrollExtent);
    await tester.pump();
    expect(cuts(), (1.0, 0.0));
  });

  group("a code block's Wrap", () {
    const long =
        "curl -fsSL https://lexe.example/install.sh | sh -s -- --home cloud";

    /// The `i`th code block's Wrap.
    Finder wrapOf([int i = 0]) => find.descendant(
      of: find.byType(CodeBlock).at(i),
      matching: find.byTooltip("Wrap long lines"),
    );

    /// The `i`th code block's Copy.
    Finder copyOf([int i = 0]) => find.descendant(
      of: find.byType(CodeBlock).at(i),
      matching: find.widgetWithText(TextButton, "Copy"),
    );

    /// The code `text`, as drawn.
    Finder codeOf(String text) => find.text(text, findRichText: true);

    /// Whether the code `text` scrolls sideways, rather than wrapping.
    bool scrolls(WidgetTester tester, String text) => find
        .ancestor(of: codeOf(text), matching: find.byType(SidewaysScroll))
        .evaluate()
        .isNotEmpty;

    testWidgets("shows, as an icon before Copy, only where a line is cut", (
      tester,
    ) async {
      await pumpMarkdown(tester, const [
        CodeMdBlock(lang: "sh", text: "ls ~/notes\n"),
        CodeMdBlock(lang: "sh", text: "$long\n"),
      ], width: 400);
      await tester.pumpAndSettle();
      expect(wrapOf(), findsNothing);
      expect(wrapOf(1), findsOneWidget);
      expect(
        find.descendant(of: wrapOf(1), matching: find.byType(Text)),
        findsNothing,
      );
      // In the bar, level with Copy, and no taller.
      final wrap = tester.getRect(wrapOf(1));
      final copy = tester.getRect(copyOf(1));
      expect(wrap.right, lessThanOrEqualTo(copy.left));
      expect(wrap.center.dy, moreOrLessEquals(copy.center.dy));
      expect(wrap.height, lessThanOrEqualTo(copy.height));
    });

    testWidgets("wraps its block's lines, then lets them scroll again", (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await pumpMarkdown(tester, const [
        CodeMdBlock(lang: "sh", text: long),
        CodeMdBlock(lang: "sh", text: "echo $long"),
      ], width: 400);
      await tester.pumpAndSettle();
      expect(tester.getSemantics(wrapOf()), isSemantics(isSelected: false));

      await tester.tap(wrapOf());
      await tester.pumpAndSettle();
      expect(scrolls(tester, long), isFalse);
      expect(tester.getSize(codeOf(long)).width, lessThanOrEqualTo(400));
      // No line is cut now, and the button stays, on.
      expect(tester.getSemantics(wrapOf()), isSemantics(isSelected: true));
      // The other block is as it was.
      expect(scrolls(tester, "echo $long"), isTrue);

      await tester.tap(wrapOf());
      await tester.pumpAndSettle();
      expect(scrolls(tester, long), isTrue);
      expect(tester.getSemantics(wrapOf()), isSemantics(isSelected: false));
      semantics.dispose();
    });

    testWidgets("breaks a word too long for a line", (tester) async {
      final word = "a" * 300;
      await pumpMarkdown(tester, [CodeMdBlock(lang: null, text: word)]);
      await tester.pumpAndSettle();
      final line = tester.getSize(codeOf(word)).height;

      await tester.tap(wrapOf());
      await tester.pumpAndSettle();
      final wrapped = tester.getSize(codeOf(word));
      expect(wrapped.width, lessThanOrEqualTo(800));
      expect(wrapped.height, greaterThanOrEqualTo(3 * line));
    });

    testWidgets("copies and selects a wrapped block's code as written", (
      tester,
    ) async {
      final copied = copies(tester);
      SelectedContent? selected;
      final word = "a" * 300;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: SelectionArea(
              onSelectionChanged: (content) => selected = content,
              child: Markdown(blocks: [CodeMdBlock(lang: null, text: word)]),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(wrapOf());
      await tester.pumpAndSettle();

      await tester.tap(copyOf());
      await tester.pumpAndSettle();
      expect(copied, [word]);

      final code = tester.getRect(codeOf(word));
      final gesture = await tester.startGesture(
        code.topLeft,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump();
      await gesture.moveTo(code.bottomRight - const Offset(1, 1));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(selected?.plainText, word);
    });

    testWidgets("stays wrapped as its reply streams", (tester) async {
      await pumpMarkdown(
        tester,
        const [CodeMdBlock(lang: "sh", text: long)],
        width: 400,
        streaming: true,
      );
      await tester.pumpAndSettle();
      await tester.tap(wrapOf());
      await tester.pumpAndSettle();

      await pumpMarkdown(
        tester,
        const [CodeMdBlock(lang: "sh", text: "$long\nls")],
        width: 400,
        streaming: true,
      );
      await pumpMarkdown(tester, const [
        CodeMdBlock(lang: "sh", text: "$long\nls"),
      ], width: 400);
      await tester.pumpAndSettle();
      expect(scrolls(tester, "$long\nls"), isFalse);
      expect(wrapOf(), findsOneWidget);
    });
  });

  testWidgets("renders rules", (tester) async {
    await pumpMarkdown(tester, const [RuleMdBlock()]);
    expect(find.byType(Divider), findsOneWidget);
  });

  test("turns blocks back into markdown for copying", () {
    const blocks = [
      HeadingMdBlock(level: 2, inlines: [TextInline(text: "Plan")]),
      ParagraphMdBlock(
        inlines: [
          StrongInline(inlines: [TextInline(text: "Bold")]),
          TextInline(text: " and "),
          LinkInline(
            url: "https://lexe.app",
            inlines: [TextInline(text: "a link")],
          ),
        ],
      ),
      ListMdBlock(
        start: 1,
        items: [
          ListItem(
            blocks: [
              ParagraphMdBlock(inlines: [TextInline(text: "one")]),
            ],
          ),
        ],
      ),
      CodeMdBlock(lang: "sh", text: "ls\n"),
    ];
    expect(
      markdownText(blocks),
      "## Plan\n\n**Bold** and [a link](https://lexe.app)\n\n1. one\n\n"
      "```sh\nls\n```",
    );
  });

  test("copies footnotes and bare links as markdown", () {
    final blocks = [
      const ParagraphMdBlock(
        inlines: [
          TextInline(text: "See "),
          LinkInline(
            url: "https://c.example",
            inlines: [TextInline(text: "https://c.example")],
          ),
        ],
      ),
      ...cited(),
    ];
    expect(
      markdownText(blocks),
      "See https://c.example\n\nMild[^1] and dry[^2]\n\n"
      "[^1]: [a.example/page](https://a.example/page)\n"
      "[^2]: Counted in [the normals](https://b.example)",
    );
  });

  test("copies a link as markdown that parses back to it", () {
    LinkInline link(String url, List<Inline> inlines) =>
        LinkInline(url: url, inlines: inlines);
    const bare = "https://a.example/x";
    final blocks = [
      ParagraphMdBlock(
        inlines: [
          link(bare, const [TextInline(text: bare)]),
          const TextInline(text: " "),
          link("https://a.example/a_(b)", const [
            TextInline(text: "a ](b) "),
            EmphasisInline(inlines: [TextInline(text: "[c]")]),
            CodeInline(text: "]("),
            TextInline(text: r" \"),
          ]),
          const TextInline(text: " "),
          link(r"https://a.example/a b(c\d<e>", const [TextInline(text: "x")]),
          const TextInline(text: " "),
          link("https://a.example/a\nb", const [TextInline(text: "y")]),
          const TextInline(text: " "),
          link("https://a.example/end.", const [
            TextInline(text: "https://a.example/end."),
          ]),
          const TextInline(text: " "),
          link("mailto:x@a.example", const [
            TextInline(text: "mailto:x@a.example"),
          ]),
        ],
      ),
    ];
    expect(
      markdownText(blocks),
      "https://a.example/x "
      r"[a \](b) *\[c\]*`](` \\](https://a.example/a_(b)) "
      r"[x](<https://a.example/a b(c\\d\<e\>>) "
      "[y](<https://a.example/a%0Ab>) "
      "[https://a.example/end.](https://a.example/end.) "
      "[mailto:x@a.example](mailto:x@a.example)",
    );
  });
}
