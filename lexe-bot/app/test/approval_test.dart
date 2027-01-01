// An approval's card says why it asks, where the client says, and what the
// call will do, where its tool says, under the question. Until it is
// answered, it stands in for its call's row.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AnsweredApprovalState,
        AnsweringApprovalState,
        ApprovalBlockContent,
        ApprovalState,
        AskedApprovalState,
        Block,
        BlocksUpdate,
        ChatSummary,
        FieldPreviewRow,
        NoteList,
        OpenChatIntent,
        PreviewNote,
        PreviewRow,
        PreviewSubject,
        PreviewView,
        RunView,
        TextPreviewRow,
        ToolStatus,
        ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxTheme, Space;
import 'package:lexe_bot/widget/blocks.dart'
    show ApprovalCard, BlockActions, ToolCallCard;

import 'block_list_test.dart' show pumpList;
import 'fake.dart';
import 'fixtures.dart';
import 'stack_test.dart' show call;

/// The client's words for a call that asks because its computer has no
/// sandbox.
const String unsandboxed =
    "This computer runs commands outside a sandbox, so the agent asks first.";

const String command = "curl -o invoice.pdf https://acme.example";

const String oldTime = "Fri, Dec 18, 2026, 3:00 – 3:30 PM";
const String newTime = "Mon, Dec 21, 2026, 3:00 – 3:30 PM";
const String note =
    "Emails the 3 guests: amy@example.com, bo@example.com, dee@example.com";

/// What a move of an event will do, as its tool says, laid out.
const PreviewView moves = PreviewView(
  subject: PreviewSubject.other,
  name: "“Project sync”",
  detail: "Fri, Dec 18, 2026, 3:00 PM",
  rows: [
    FieldPreviewRow(label: "Time", from: oldTime, to: newTime),
    FieldPreviewRow(label: "Place", from: "none", to: "Room 4"),
    FieldPreviewRow(label: "Invites", to: "dee@example.com"),
    TextPreviewRow(text: "Changes how the event repeats"),
  ],
  notes: [PreviewNote(text: note)],
);

/// What an older home says of a move, in sentences: a name and plain rows.
const PreviewView moved = PreviewView(
  subject: PreviewSubject.other,
  name: "“cool event with cool people”, Fri, Dec 18, 2026, 12:30 PM",
  rows: [
    TextPreviewRow(
      text: "Moves the event to Fri, Dec 18, 2026, 1:30 – 2:30 PM",
    ),
    TextPreviewRow(text: "Emails the guest, bo@example.com"),
  ],
  notes: [],
);

/// The card of an approval of `shell` to run `detail` in `state`, with `why`,
/// saying what the call will do as `preview` lays it out, on a page `width` by
/// `height`.
Future<void> pumpCard(
  WidgetTester tester, {
  String? why,
  PreviewView? preview,
  ApprovalState state = const AskedApprovalState(signed: false),
  String detail = command,
  double width = 800,
  double height = 900,
}) async {
  tester.view.physicalSize = Size(width, height) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: ApprovalCard(
          approval: ApprovalBlockContent(
            call: "n-call",
            name: "shell",
            title: ToolTitle(action: "Running", detail: detail),
            input: '{"command": "$detail"}',
            preview: preview,
            state: state,
            why: why,
            always: false,
            callsConnector: false,
            showsInput: false,
            alwaysAsks: false,
          ),
          actions: BlockActions(
            dispatch: t.store.dispatch,
            send: (_) {},
            goOn: () {},
            picture: t.store.picture,
            attached: t.store.attached,
            report: t.store.reportReply,
            blocks: t.store.blocks,
            models: t.store.models,
            homes: t.store.homes,
            settings: t.store.settings,
            modelName: t.store.modelName,
            chat: "a",
            run: RunView.waitingApproval,
            onEdit: (_) {},
            onCredits: () {},
            onMemory: () {},
            onAbout: () {},
            onFile: (_, {folder = false}) {},
            onBrowser: ({required control}) {},
          ),
        ),
      ),
    ),
  );
}

/// The card's lines of text.
Finder texts() =>
    find.descendant(of: find.byType(ApprovalCard), matching: find.byType(Text));

/// The approval that `store`'s open chat asks, if any.
ApprovalBlockContent? asked(ClientStore store) => [
  for (final key in store.blocks.keys)
    if (store.blocks[key].value.content case final ApprovalBlockContent a
        when a.state is AskedApprovalState)
      a,
].firstOrNull;

/// Opens `store`'s chat titled `title`, once it shows.
Future<void> openChat(ClientStore store, String title) async {
  ChatSummary? chat() =>
      store.chats.value.where((chat) => chat.title == title).firstOrNull;
  await until(() => chat() != null);
  store.dispatch(OpenChatIntent(chat: chat()!.id));
}

void main() {
  testWidgets("says why under the question, while asked or answered", (
    tester,
  ) async {
    for (final state in const [
      AskedApprovalState(signed: false),
      AnsweringApprovalState(allow: true),
    ]) {
      await pumpCard(tester, why: unsandboxed, state: state);
      final question = find.textContaining("Allow:");
      final why = find.text(unsandboxed);
      expect(why, findsOne);
      final top = tester.getTopLeft(why).dy;
      expect(top, greaterThan(tester.getBottomLeft(question).dy));
      expect(top, lessThan(tester.getTopLeft(find.text("Details")).dy));
    }

    // In a quieter style than the question's.
    final question = tester.widget<Text>(find.textContaining("Allow:"));
    final why = tester.widget<Text>(find.text(unsandboxed));
    expect(why.style!.fontSize, lessThan(question.style!.fontSize!));
    expect(why.style!.fontVariations, [
      Fonts.of(Brightness.light).weightNormal,
    ]);
  });

  testWidgets("asks in its call's words, not by the tool's name", (
    tester,
  ) async {
    await pumpCard(tester);
    final question = "Allow: Running  $command";
    expect(find.text(question, findRichText: true), findsOne);
    expect(find.textContaining("shell"), findsNothing);
  });

  testWidgets("leaves out its call's detail where a preview says more", (
    tester,
  ) async {
    await pumpCard(tester, preview: moves);
    expect(find.text("Allow: Running", findRichText: true), findsOne);
    expect(find.textContaining(command, findRichText: true), findsNothing);
  });

  testWidgets("says nothing more where the client gives no why", (
    tester,
  ) async {
    await pumpCard(tester, why: unsandboxed);
    final withWhy = texts().evaluate().length;
    await pumpCard(tester);
    expect(texts(), findsExactly(withWhy - 1));
    expect(find.text(unsandboxed), findsNothing);
  });

  testWidgets("lays out what the call will do under why, in order", (
    tester,
  ) async {
    for (final state in const [
      AskedApprovalState(signed: false),
      AnsweringApprovalState(allow: true),
    ]) {
      await pumpCard(tester, why: unsandboxed, preview: moves, state: state);
      // What it acts on, each row, then the note, above the details.
      final shown = [
        unsandboxed,
        "“Project sync”",
        "Fri, Dec 18, 2026, 3:00 PM",
        "Time",
        "Place",
        "Invites",
        "Changes how the event repeats",
        note,
        "Details",
      ];
      for (var i = 1; i < shown.length; i++) {
        final above = tester.getBottomLeft(find.text(shown[i - 1])).dy;
        expect(
          tester.getTopLeft(find.text(shown[i])).dy,
          greaterThanOrEqualTo(above),
        );
      }
    }

    // The name past the icon, as the question is, and stronger than the
    // rows; when it is, quieter.
    final question = find.textContaining("Allow:");
    final name = find.text(moves.name);
    expect(tester.getTopLeft(name).dx, tester.getTopLeft(question).dx);
    final named = tester.widget<Text>(name).style!;
    final row = tester.widget<Text>(find.text("Room 4")).style!;
    expect(named.fontSize, greaterThan(row.fontSize!));
    expect(named.fontVariations, [Fonts.of(Brightness.light).weightSemiBold]);
    final when = tester.widget<Text>(find.text(moves.detail!)).style!;
    expect(when.color, isNot(row.color));
  });

  testWidgets("heads the card with the question and the name as one", (
    tester,
  ) async {
    // The gaps from the line above the name to it, and from it to its detail.
    Future<(double, double)> gaps({String? why}) async {
      await pumpCard(tester, why: why, preview: moves);
      final name = find.text(moves.name);
      final above = find.textContaining(why ?? "Allow:");
      final detail = find.text(moves.detail!);
      return (
        tester.getTopLeft(name).dy - tester.getBottomLeft(above).dy,
        tester.getTopLeft(detail).dy - tester.getBottomLeft(name).dy,
      );
    }

    // The detail, a subtitle, sits farther from the name than the name from
    // the question; why parts the two, so that the name heads a section.
    expect(await gaps(), (0, Space.s100));
    expect(await gaps(why: unsandboxed), (Space.s300, 0));
  });

  testWidgets("lines up its labels, and a plain row across both columns", (
    tester,
  ) async {
    await pumpCard(tester, preview: moves);
    final labels = ["Time", "Place", "Invites"].map(find.text);
    final values = [oldTime, "none", "dee@example.com"].map(find.text);
    final labelX = labels.map((label) => tester.getTopLeft(label).dx).toSet();
    final valueX = values.map((value) => tester.getTopLeft(value).dx).toSet();
    expect(labelX, hasLength(1));
    expect(valueX, hasLength(1));
    // Each label on a line of its own, as tall as its value's.
    final line = tester.getSize(find.text("dee@example.com")).height;
    for (final label in labels) {
      expect(tester.getSize(label).height, line);
    }
    expect(
      valueX.single,
      greaterThan(tester.getTopRight(find.text("Invites")).dx),
    );
    final plain = find.text("Changes how the event repeats");
    expect(tester.getTopLeft(plain).dx, labelX.single);
  });

  testWidgets("shows a change from one side, by an arrow, to the other", (
    tester,
  ) async {
    for (final width in [800.0, 390.0]) {
      await pumpCard(tester, preview: moves, width: width);
      expect(tester.takeException(), isNull);
      final arrows = find.byIcon(LxIcons.arrowRight);
      expect(arrows, findsExactly(2));
      expect(find.text("→", findRichText: true), findsNothing);

      // Sides that fit share a line, the arrow between them.
      final (none, room) = (find.text("none"), find.text("Room 4"));
      final short = tester.getCenter(arrows.last);
      expect(short.dx, greaterThan(tester.getTopRight(none).dx));
      expect(short.dx, lessThan(tester.getTopLeft(room).dx));
      expect(tester.getTopLeft(room).dy, tester.getTopLeft(none).dy);

      // Sides that don't stack: the first, then the arrow and the second,
      // none cut.
      final long = tester.getCenter(arrows.first);
      expect(
        tester.getTopLeft(find.text(newTime)).dy,
        greaterThan(tester.getBottomLeft(find.text(oldTime)).dy - 1),
      );
      expect(long.dx, lessThan(tester.getTopLeft(find.text(newTime)).dx));
      expect(long.dy, lessThan(tester.getBottomLeft(find.text(newTime)).dy));
      for (final side in [oldTime, newTime]) {
        expect(tester.widget<Text>(find.text(side)).maxLines, isNull);
      }

      // The second side stronger than the first.
      final first = tester.widget<Text>(find.text(oldTime)).style!;
      final second = tester.widget<Text>(find.text(newTime)).style!;
      expect(second.fontVariations, [Fonts.of(Brightness.light).weightMedium]);
      expect(first.color, isNot(second.color));
    }

    // Read out as one: a change from one side to the other, else a label
    // and what it is set to.
    final semantics = tester.ensureSemantics();
    expect(find.bySemanticsLabel("Time: from $oldTime to $newTime"), findsOne);
    expect(find.bySemanticsLabel("Invites: dee@example.com"), findsOne);
    semantics.dispose();
  });

  testWidgets("keeps a long side, or a long label, within the card", (
    tester,
  ) async {
    const long = PreviewView(
      subject: PreviewSubject.other,
      name: "“Project sync”",
      rows: [
        FieldPreviewRow(
          label: "Placeholder label ab",
          from: "none",
          to: "https://meet.example.com/abcdefghijklmnopqrstuvwxyz0123456789",
        ),
      ],
      notes: [],
    );
    await pumpCard(tester, preview: long, width: 390);
    expect(tester.takeException(), isNull);

    // At twice the text's size, the label wraps within its share.
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await pumpCard(tester, preview: long, width: 390);
    expect(tester.takeException(), isNull);
  });

  testWidgets("shows each note apart, after the rows, with an icon", (
    tester,
  ) async {
    for (final width in [800.0, 390.0]) {
      await pumpCard(tester, preview: moves, width: width);
      final shown = find.text(note);
      final mail = find.byIcon(LxIcons.mail);
      expect(shown, findsOne);
      expect(mail, findsOne);
      expect(
        tester.getTopLeft(mail).dy,
        greaterThanOrEqualTo(
          tester.getBottomLeft(find.text("Changes how the event repeats")).dy,
        ),
      );
      expect(
        tester.getTopRight(mail).dx,
        lessThan(tester.getTopLeft(shown).dx),
      );
      expect(tester.widget<Text>(shown).maxLines, isNull);
    }
  });

  /// The card [text] is in, of the event's and of what the call does to it.
  Finder cardOf(String text) => find
      .ancestor(of: find.text(text), matching: find.byType(DecoratedBox))
      .first;

  /// [moves], as the preview of a call that `subject` says, with `rows`.
  PreviewView ofEvent(PreviewSubject subject, List<PreviewRow> rows) =>
      PreviewView(
        subject: subject,
        name: moves.name,
        detail: moves.detail,
        rows: rows,
        notes: moves.notes,
      );

  testWidgets("shows a changed event, then its changes in their own card", (
    tester,
  ) async {
    final preview = ofEvent(PreviewSubject.changedEvent, moves.rows);
    for (final width in [800.0, 390.0]) {
      await pumpCard(tester, preview: preview, width: width);
      expect(tester.takeException(), isNull);
      expect(find.byIcon(LxIcons.calendar), findsOne);
      final entry = tester.getRect(cardOf(moves.name));
      final changes = tester.getRect(cardOf("Time"));
      final label = tester.getRect(find.text("Changes"));
      expect(tester.getRect(cardOf(moves.detail!)), entry);
      expect(tester.getRect(cardOf("Changes how the event repeats")), changes);
      expect(label.top, greaterThanOrEqualTo(entry.bottom));
      expect(changes.top, greaterThanOrEqualTo(label.bottom));
      expect(
        tester.getRect(find.text(note)).top,
        greaterThanOrEqualTo(changes.bottom),
      );
      expect(changes.width, entry.width);
    }
  });

  testWidgets("shows a deleted event, then what else it does, unlabelled", (
    tester,
  ) async {
    const every = "Deletes every occurrence";
    const deleted = PreviewSubject.deletedEvent;
    await pumpCard(
      tester,
      preview: ofEvent(deleted, const [TextPreviewRow(text: every)]),
    );
    expect(
      tester.getRect(cardOf(every)).top,
      greaterThan(tester.getRect(cardOf(moves.name)).bottom),
    );
    expect(find.text("Changes"), findsNothing);
  });

  testWidgets("shows an added event with its rows in its own card", (
    tester,
  ) async {
    const place = "Harbor Room, 4th floor";
    const added = PreviewSubject.addedEvent;
    await pumpCard(
      tester,
      preview: ofEvent(added, const [
        FieldPreviewRow(label: "Place", to: place),
      ]),
    );
    expect(tester.getRect(cardOf(place)), tester.getRect(cardOf(moves.name)));
    expect(find.text("Changes"), findsNothing);
  });

  testWidgets("wraps a new event's long description beside its label", (
    tester,
  ) async {
    final description = List.filled(12, "Bring last quarter's data").join(" ");
    await pumpCard(
      tester,
      preview: ofEvent(PreviewSubject.addedEvent, [
        const FieldPreviewRow(label: "Place", to: "Harbor Room, 4th floor"),
        FieldPreviewRow(label: "Description", to: description),
      ]),
      width: 390,
      // Room for the whole card, which the app's list scrolls.
      height: 2000,
    );
    expect(tester.takeException(), isNull);
    final value = find.text(description);
    final shown = tester.renderObject<RenderParagraph>(
      find.descendant(of: value, matching: find.byType(RichText)),
    );
    expect(shown.didExceedMaxLines, isFalse);
    // Over several lines, all of them past the label.
    final line = tester.getSize(find.text("Harbor Room, 4th floor")).height;
    expect(tester.getSize(value).height, greaterThan(line * 4));
    expect(
      tester.getTopLeft(value).dx,
      greaterThan(tester.getTopRight(find.text("Description")).dx),
    );
  });

  testWidgets("shows an older home's sentences, its first line strong", (
    tester,
  ) async {
    for (final width in [800.0, 390.0]) {
      await pumpCard(tester, why: unsandboxed, preview: moved, width: width);
      expect(tester.takeException(), isNull);
      final name = find.text(moved.name);
      final [first, second] = [
        for (final row in moved.rows) find.text((row as TextPreviewRow).text),
      ];
      // A long line wraps, none is cut, and a gap parts the rows, so that a
      // wrapped row doesn't read as two.
      final named = tester.widget<Text>(name).style!;
      final line = named.fontSize! * named.height!;
      expect(tester.getSize(name).height, greaterThan(line * 1.5));
      expect(tester.widget<Text>(name).maxLines, isNull);
      for (final (above, below) in [(name, first), (first, second)]) {
        final gap =
            tester.getTopLeft(below).dy - tester.getBottomLeft(above).dy;
        expect(gap, greaterThanOrEqualTo(Space.s200));
      }
      expect(tester.getTopLeft(first).dx, tester.getTopLeft(name).dx);
      expect(find.byIcon(LxIcons.arrowRight), findsNothing);
      expect(find.byIcon(LxIcons.mail), findsNothing);
    }
  });

  testWidgets("shows a name alone, where its tool says no more", (
    tester,
  ) async {
    const alone = PreviewView(
      subject: PreviewSubject.other,
      name: "Deletes it",
      rows: [],
      notes: [],
    );
    await pumpCard(tester, why: unsandboxed, preview: alone);
    final name = find.text("Deletes it");
    expect(name, findsOne);
    expect(
      tester.getTopLeft(name).dy,
      greaterThan(tester.getBottomLeft(find.text(unsandboxed)).dy),
    );
    expect(
      tester.getBottomLeft(name).dy,
      lessThan(tester.getTopLeft(find.text("Details")).dy),
    );
  });

  testWidgets("says nothing more where its tool says nothing more", (
    tester,
  ) async {
    await pumpCard(tester, why: unsandboxed);
    // No name, label or note, and the details right under why.
    for (final word in [moves.name, "Time", "Invites", note]) {
      expect(find.text(word), findsNothing);
    }
    final gap =
        tester.getTopLeft(find.text("Details")).dy -
        tester.getBottomLeft(find.text(unsandboxed)).dy;
    expect(gap, lessThan(Space.s400));
  });

  testWidgets("shows each line as the text it is", (tester) async {
    const said = ["<b>Sync</b> &amp;", "[Sync](https://evil.example) *now*"];
    final preview = PreviewView(
      subject: PreviewSubject.other,
      name: said[0],
      rows: [TextPreviewRow(text: said[1])],
      notes: [],
    );
    await pumpCard(tester, preview: preview);
    for (final line in said) {
      expect(find.text(line), findsOne);
    }
  });

  testWidgets("stands in for its call's row until it is answered", (
    tester,
  ) async {
    final waiting = call(
      "c",
      command,
      action: "Running",
      status: ToolStatus.waiting,
    );
    const ask = Block(
      key: "p",
      at: 2,
      content: ApprovalBlockContent(
        call: "n-c",
        name: "shell",
        title: ToolTitle(action: "Running", detail: command),
        input: "{}",
        preview: moves,
        state: AskedApprovalState(signed: false),
        always: false,
        callsConnector: false,
        showsInput: false,
        alwaysAsks: false,
      ),
    );
    final t = await pumpList(
      tester,
      blocks: [userBlock("u", "Get the invoice"), waiting, ask],
      run: RunView.waitingApproval,
    );
    expect(find.byType(ApprovalCard), findsOne);
    expect(find.byType(ToolCallCard), findsNothing);
    expect(find.text(moves.name), findsOne);

    t.apply(
      const BlocksUpdate(
        chat: "a",
        blocks: [
          Block(
            key: "p",
            at: 2,
            content: ApprovalBlockContent(
              call: "n-c",
              name: "shell",
              title: ToolTitle(action: "Running", detail: command),
              input: "{}",
              preview: moves,
              state: AnsweredApprovalState(allow: true),
              always: false,
              callsConnector: false,
              showsInput: false,
              alwaysAsks: false,
            ),
          ),
        ],
      ),
    );
    await tester.pump();
    expect(find.byType(ApprovalCard), findsNothing);
    expect(find.byType(ToolCallCard), findsOne);
    expect(find.text(moves.name), findsNothing);
    // An allowed call has no mark, and a denied one says so.
    expect(find.text("Allowed"), findsNothing);
    t.apply(
      const BlocksUpdate(
        chat: "a",
        blocks: [
          Block(
            key: "p",
            at: 2,
            content: ApprovalBlockContent(
              call: "n-c",
              name: "shell",
              title: ToolTitle(action: "Running", detail: command),
              input: "{}",
              preview: moves,
              state: AnsweredApprovalState(allow: false),
              always: false,
              callsConnector: false,
              showsInput: false,
              alwaysAsks: false,
            ),
          ),
        ],
      ),
    );
    await tester.pump();
    expect(find.text("Denied"), findsOne);
  });

  test("on the fake, a call outside the sandbox says so", () async {
    final store = startFake("sandbox_off_waiting");
    await openChat(store, "This week's notes");
    await until(() => asked(store) != null);
    expect(asked(store)!.name, "shell");
    expect(asked(store)!.why, unsandboxed);
  });

  test("on the fake, a press that pays says what it settles", () async {
    final store = startFake("paying_press_waiting");
    await openChat(store, "A USB-C cable");
    await until(() => asked(store) != null);
    expect(asked(store)!.name, "browser_click");
    expect(
      asked(store)!.why,
      "This commits your money. It can't be taken back.",
    );
    const shown = PreviewView(
      subject: PreviewSubject.other,
      name: "Press “Place your order” on shop.example",
      rows: [
        TextPreviewRow(
          text:
              "Anker USB-C cable, \$13.01 total (\$11.99 + \$1.02 tax), free "
              "delivery Tue, Visa ending 4242",
        ),
      ],
      notes: [],
    );
    expect(asked(store)!.preview, shown);
  });

  test("on the fake, a change of an event says what it does", () async {
    final store = startFake("event_change_waiting");
    await openChat(store, "Project sync");
    await until(() => asked(store) != null);
    expect(asked(store)!.name, "update_event");
    // Its times tied, so that a range keeps to one line.
    const shown = PreviewView(
      subject: PreviewSubject.changedEvent,
      name: "“Project sync”",
      detail: "Fri, Dec 18, 2026, 3:00\u00a0PM",
      rows: [
        FieldPreviewRow(
          label: "Time",
          from: "Fri, Dec 18, 2026, 3:00\u00a0–\u2060\u00a03:30\u00a0PM",
          to: "Mon, Dec 21, 2026, 3:00\u00a0–\u2060\u00a03:30\u00a0PM",
        ),
        FieldPreviewRow(label: "Invites", to: "dee@example.com"),
      ],
      notes: [
        PreviewNote(
          text: note,
          list: NoteList(
            lead: "Emails the 3 guests:",
            items: ["amy@example.com", "bo@example.com", "dee@example.com"],
          ),
        ),
      ],
    );
    expect(asked(store)!.preview, shown);
  });
}
