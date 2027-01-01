import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/date_format.dart' show formatDayAndTime;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show AssistantMessage, UserMessage;
import 'package:lexe_bot/widget/components.dart' show Spinner;

import 'approval_test.dart' show openChat;
import 'block_list_test.dart' show file;
import 'fake.dart' show drawUntil, untilShown;
import 'fixtures.dart' show TestStore, chatView, copies, homes, replyBlock;
import 'model_setting_test.dart' show startOnFake;
import 'privacy_settings_test.dart' show press;
import 'shared_links_test.dart' show expectPrivate, links, openSharedLinks;

const title = "Saturday river walk";
const lunch = "Where could we stop for lunch?";
const hint = "Open a message’s menu and choose Share snapshot.";
const disclosure =
    "Anyone with the link can read this copy. "
    "Attachments, files and tool steps are left out.";
final entry = find.text("Share snapshot");
final share = find.widgetWithText(FilledButton, "Share");
final cancel = find.widgetWithText(TextButton, "Cancel");
final done = find.widgetWithText(TextButton, "Done");
final copy = find.widgetWithText(OutlinedButton, "Copy link");
final replyMenus = find.byTooltip("More for this reply");
final messageMenus = find.byTooltip("More for this message");

Future<void> mount(
  WidgetTester tester,
  ClientStore store, {
  ThemeMode theme = ThemeMode.light,
}) => tester.pumpWidget(
  AppearanceScope(
    appearance: Appearance(theme),
    child: MaterialApp(
      theme: theme == ThemeMode.dark ? LxTheme.dark() : LxTheme.light(),
      home: Scaffold(body: ChatPane(store: store)),
    ),
  ),
);

Future<({ClientStore store, List<rs.Intent> sent})> start(
  WidgetTester tester, {
  String scenario = "chat_snapshots",
  String chat = title,
}) async {
  final app = await startOnFake(tester, scenario: scenario);
  tester.view.physicalSize =
      const Size(1200, 1100) * tester.view.devicePixelRatio;
  await mount(tester, app.store);
  await tester.runAsync(() => openChat(app.store, chat));
  await drawUntil(
    tester,
    () =>
        app.store.chat.value?.title == chat &&
        replyMenus.hitTestable().evaluate().isNotEmpty &&
        (scenario == "signed_in" ||
            app.store.home(app.store.chat.value!.home)?.sharesSnapshots ==
                true),
    what: "the chat, its replies and its home’s capability",
  );
  await tester.pumpAndSettle();
  return app;
}

Future<void> review(WidgetTester tester, Finder trigger) async {
  await press(tester, trigger);
  await tester.pumpAndSettle();
  await tester.tap(entry);
  await untilShown(tester, find.text("Markdown preview"));
  await tester.pumpAndSettle();
}

Finder tick(String text) => find.widgetWithText(CheckboxListTile, text);

rs.SnapshotReviewView snapshot(ClientStore store) =>
    store.chat.value!.snapshot!;

Future<void> untickLunch(WidgetTester tester, ClientStore store) async {
  await tester.tap(tick(lunch));
  await drawUntil(
    tester,
    () => !snapshot(store).text.contains(lunch),
    what: "the preview without the lunch question",
  );
}

void focused(WidgetTester tester, Finder target) {
  final text = find.descendant(of: target, matching: find.byType(Text));
  expect(Focus.of(tester.element(text)).hasPrimaryFocus, isTrue);
}

Future<void> showChatLinks(WidgetTester tester) async {
  await press(tester, find.byTooltip("Chat actions"));
  await tester.pumpAndSettle();
  await press(tester, find.text("Shared links"));
  await tester.pumpAndSettle();
}

Future<void> stopSharing(WidgetTester tester, ClientStore store) async {
  await press(tester, find.widgetWithText(OutlinedButton, "Stop sharing"));
  await tester.pumpAndSettle();
  expect(find.text("Stop sharing this snapshot?"), findsOne);
  await tester.tap(find.widgetWithText(FilledButton, "Stop sharing"));
  await drawUntil(tester, () => links(store).isEmpty, what: "the copy revoked");
  await tester.pumpAndSettle();
  expect(find.text("Chat snapshot"), findsNothing);
  expect(find.text(hint), findsOne);
}

void main() {
  testWidgets("snapshot entries are absent on a home without publication", (
    tester,
  ) async {
    await start(tester, scenario: "signed_in", chat: "Tidy Downloads");
    await press(tester, replyMenus.hitTestable().last);
    expect(entry, findsNothing);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await press(tester, find.byTooltip("Chat actions"));
    expect(find.text("Shared links"), findsNothing);
  });

  testWidgets("snapshot entry needs text and works on an earlier reply", (
    tester,
  ) async {
    final app = TestStore()..signIn();
    addTearDown(app.store.close);
    final home = homes.first;
    app.apply(
      rs.HomesUpdate(
        homes: [
          rs.HomeView(
            id: home.id,
            kind: home.kind,
            name: home.name,
            selected: true,
            state: home.state,
            connections: home.connections,
            connectors: home.connectors,
            connect: home.connect,
            newChat: home.newChat,
            files: home.files,
            memory: home.memory,
            secrets: home.secrets,
            sharesSnapshots: true,
          ),
        ],
      ),
    );
    app.openChat([
      rs.Block(
        key: "attachment",
        at: 1,
        content: rs.UserBlockContent(
          node: "attachment",
          text: "",
          shown: const [],
          attachments: [file("notes.txt")],
          mine: true,
          continues: false,
        ),
      ),
      replyBlock("earlier", "I read your attachment."),
      replyBlock("later", "Here is what I found."),
    ]);
    await mount(tester, app.store);
    await tester.pumpAndSettle();
    await tester.longPress(find.text("notes.txt"));
    await tester.pumpAndSettle();
    expect(find.text("Go back to before this message"), findsOne);
    expect(entry, findsNothing);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();

    final earlier = find.text("I read your attachment.", findRichText: true);
    final row = find.ancestor(
      of: earlier,
      matching: find.byType(AssistantMessage),
    );
    await tester.tap(earlier);
    await tester.pump();
    await press(tester, find.descendant(of: row, matching: replyMenus));
    await tester.pumpAndSettle();
    expect(find.text("New chat from here"), findsNothing);
    expect(entry.hitTestable(), findsOne);
    await press(tester, entry);
    expect(
      app.dispatched.whereType<rs.ReviewSnapshotIntent>().single.through,
      "node-earlier",
    );
  });

  testWidgets(
    "snapshot selects through the message, keeps a last tick and restores focus",
    (tester) async {
      final (:store, :sent) = await start(tester);
      final text = find.text(
        "Can you put that into a short plan I can send to everyone?",
      );
      final message = find.ancestor(
        of: text,
        matching: find.byType(UserMessage),
      );
      final node = tester.widget<UserMessage>(message).user.node;
      final trigger = find.descendant(of: message, matching: messageMenus);
      final triggerIcon = find.descendant(
        of: trigger,
        matching: find.byIcon(LxIcons.more),
      );
      final focus = Focus.of(tester.element(triggerIcon));
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: tester.getCenter(text));
      await tester.pump();
      await review(tester, trigger);
      await mouse.removePointer();
      focused(tester, cancel);
      expect(sent.whereType<rs.ReviewSnapshotIntent>().single.through, node);
      expect(find.text(disclosure), findsOne);
      expect(find.text("5 of 5 messages"), findsOne);
      expect(
        tester.widgetList<CheckboxListTile>(find.byType(CheckboxListTile)),
        everyElement(
          isA<CheckboxListTile>().having((box) => box.value, "checked", true),
        ),
      );
      expect(find.text(snapshot(store).text), findsOne);
      expect(snapshot(store).text, isNot(contains("Meet at **10 am")));

      await untickLunch(tester, store);
      final count = tester.getSemantics(find.text("4 of 5 messages"));
      expect(count, isSemantics(label: "4 of 5 messages", isLiveRegion: true));
      expect(tester.widget<CheckboxListTile>(tick(lunch)).value, isFalse);
      expect(find.text(snapshot(store).text), findsOne);

      for (final selected in snapshot(
        store,
      ).messages.skip(1).where((m) => m.included)) {
        await tester.tap(tick(selected.excerpt));
        await drawUntil(
          tester,
          () => !snapshot(
            store,
          ).messages.firstWhere((m) => m.id == selected.id).included,
          what: "the message unticked",
        );
      }
      final kept = tick(snapshot(store).messages.first.excerpt);
      expect(find.text("1 of 5 messages"), findsOne);
      expect(tester.widget<CheckboxListTile>(kept).onChanged, isNull);
      final keptSemantics = tester.getSemantics(kept).getSemanticsData();
      expect(
        keptSemantics.label,
        contains(snapshot(store).messages.first.speaker),
      );
      expect(
        keptSemantics.label,
        contains(snapshot(store).messages.first.excerpt),
      );
      expect(keptSemantics.hint, "At least one message must stay selected.");
      await press(tester, cancel);
      await drawUntil(
        tester,
        () => store.chat.value?.snapshot == null,
        what: "the review closed",
      );
      expect(focus.hasPrimaryFocus, isTrue);
      expect(links(store), isEmpty);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets("snapshot stays fixed as a later reply arrives", (tester) async {
    final (:store, sent: _) = await start(tester);
    await review(tester, replyMenus.hitTestable().last);
    final before = snapshot(store);
    final keys = store.blocks.keys.toSet();
    store.dispatch(
      rs.SendIntent(chat: store.chat.value!.id, text: "Quick thanks"),
    );
    await drawUntil(
      tester,
      () => store.blocks.keys.any(
        (key) =>
            !keys.contains(key) &&
            store.blocks[key].value.content is rs.AssistantBlockContent &&
            !(store.blocks[key].value.content as rs.AssistantBlockContent)
                .streaming,
      ),
      what: "a new reply has finished",
    );
    expect(snapshot(store), before);
    expect(find.text(before.text), findsOne);
    expect(find.text("6 of 6 messages"), findsOne);
  });

  testWidgets("snapshot failure keeps the changed ticks and exact preview", (
    tester,
  ) async {
    final (:store, sent: _) = await start(
      tester,
      scenario: "chat_snapshot_fails",
    );
    await review(tester, replyMenus.hitTestable().last);
    await untickLunch(tester, store);
    final before = snapshot(store).text;
    await tester.tap(share);
    await untilShown(
      tester,
      find.text("Couldn't share this snapshot. Try again."),
    );
    expect(tester.widget<CheckboxListTile>(tick(lunch)).value, isFalse);
    expect(find.text(before), findsOne);
    expect(find.text("5 of 6 messages"), findsOne);
    expect(tester.widget<FilledButton>(share).onPressed, isNotNull);
    expect(links(store), isEmpty);
  });

  testWidgets("snapshot copies privately and stops from both link lists", (
    tester,
  ) async {
    final (:store, :sent) = await start(tester);
    final clipboard = copies(tester);

    Future<void> publish() async {
      await review(tester, replyMenus.hitTestable().last);
      await tester.tap(share);
      await untilShown(tester, find.text("Snapshot shared"));
      await untilShown(tester, copy);
      await tester.pumpAndSettle();
    }

    await publish();
    expect(sent.whereType<rs.ShareSnapshotIntent>(), hasLength(1));
    focused(tester, copy);
    expectPrivate(tester, store);
    expect(clipboard, isEmpty);
    await press(tester, copy);
    await tester.pumpAndSettle();
    expect(find.text("Link copied").hitTestable(), findsOne);
    expect(
      clipboard.length == 1 && clipboard.single == links(store).single.link,
      isTrue,
    );
    expectPrivate(tester, store);
    await press(tester, done);
    await drawUntil(
      tester,
      () => store.chat.value?.snapshot == null,
      what: "review closed",
    );

    await showChatLinks(tester);
    expect(find.text("Chat snapshot"), findsOne);
    expect(copy, findsOne);
    expect(
      find.text(formatDayAndTime(links(store).single.publishedAt)),
      findsOne,
    );
    await stopSharing(tester, store);
    await press(tester, done);
    await tester.pumpAndSettle();

    await publish();
    await press(tester, done);
    await openSharedLinks(tester, store);
    expect(find.text("Chat snapshot"), findsOne);
    expect(copy, findsOne);
    expect(
      find.text(
        "$title · ${formatDayAndTime(links(store).single.publishedAt)}",
      ),
      findsOne,
    );
    await stopSharing(tester, store);
  });

  const why = "The upload stopped before it finished. Try sharing again.";
  for (final (width, height, theme) in [
    (320, 568, ThemeMode.light),
    (390, 844, ThemeMode.dark),
  ]) {
    for (final (name, status) in [
      ("reviewing", const rs.ReviewingSnapshotStatus()),
      ("failed", const rs.FailedSnapshotStatus(why: why)),
      ("sharing", const rs.SharingSnapshotStatus()),
    ]) {
      testWidgets("snapshot $name scrolls at ${width}x$height at 3.12x", (
        tester,
      ) async {
        final app = TestStore()..signIn();
        addTearDown(app.store.close);
        tester.platformDispatcher.textScaleFactorTestValue = 3.12;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        tester.view.physicalSize =
            Size(width.toDouble(), height.toDouble()) *
            tester.view.devicePixelRatio;
        addTearDown(tester.view.resetPhysicalSize);
        final markdown = List.filled(12, "**A long chat message.**").join("\n");
        final messages = [
          for (var index = 0; index < 12; index++)
            rs.SnapshotMessageView(
              id: "$index",
              speaker: "You",
              excerpt: "An excerpt from message ${index + 1}",
              included: true,
            ),
        ];
        void show(rs.SnapshotStatus status) => app.apply(
          rs.ChatUpdate(
            chat: rs.ChatView(
              id: chatView.id,
              home: chatView.home,
              title: chatView.title,
              run: rs.RunView.idle,
              modelQuiet: false,
              pending: false,
              held: true,
              browser: false,
              snapshot: rs.SnapshotReviewView(
                id: "review",
                text: markdown,
                status: status,
                messages: messages,
              ),
            ),
          ),
        );

        app.openChat([]);
        await mount(tester, app.store, theme: theme);
        show(const rs.ReviewingSnapshotStatus());
        await tester.pumpAndSettle();

        final scroll = find.descendant(
          of: find.byKey(const ValueKey("snapshot messages")),
          matching: find.byType(Scrollable),
        );
        final preview = find.text("Markdown preview");
        final sharing = status is rs.SharingSnapshotStatus;
        if (status is rs.FailedSnapshotStatus) {
          await tester.scrollUntilVisible(preview, 160, scrollable: scroll);
          await tester.pump();
          await tester.tap(share);
          show(status);
          await tester.pumpAndSettle();
          final reason = find.text(why);
          final reasonScroll = find.ancestor(
            of: reason,
            matching: find.byType(Scrollable),
          );
          expect(
            tester.getRect(reason).overlaps(tester.getRect(reasonScroll)),
            isTrue,
          );
          // Start again from the top to check the first row.
          tester.state<ScrollableState>(scroll).position.jumpTo(0);
          await tester.pump();
        } else if (sharing) {
          await tester.tap(share);
          await tester.tap(share);
          show(status);
          await tester.pump();
          await tester.binding.handlePopRoute();
          await tester.pump();
          expect(
            app.dispatched.whereType<rs.ShareSnapshotIntent>(),
            hasLength(1),
          );
          expect(find.byType(Spinner), findsOne);
        }

        final publish = sharing
            ? find.widgetWithText(FilledButton, "Sharing…")
            : share;
        void expectActions() {
          expect(cancel.hitTestable(), findsOne);
          expect(publish.hitTestable(), findsOne);
          expect(tester.widget<TextButton>(cancel).onPressed == null, sharing);
          expect(
            tester.widget<FilledButton>(publish).onPressed == null,
            sharing,
          );
        }

        expectActions();
        expect(tester.takeException(), isNull);
        for (final message in messages) {
          final checkbox = find.descendant(
            of: tick(message.excerpt),
            matching: find.byType(Checkbox),
          );
          await tester.scrollUntilVisible(checkbox, 160, scrollable: scroll);
          await tester.pump();
          final viewport = tester.getRect(scroll);
          expect(viewport.contains(tester.getCenter(checkbox)), isTrue);
          if (!sharing) expect(checkbox.hitTestable(), findsOne);
          expect(tester.widget<Checkbox>(checkbox).onChanged == null, sharing);
          expectActions();
        }
        await tester.scrollUntilVisible(preview, 160, scrollable: scroll);
        await tester.pump();
        expect(preview.hitTestable(), findsOne);
        expect(find.text(markdown), findsOne);
        expectActions();
        expect(tester.takeException(), isNull);
      });
    }
  }
}
