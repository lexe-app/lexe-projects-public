// The words of Connections, whole on a phone at the largest text, in the
// app's font. These tests live apart from the others because the font stays
// loaded.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/widget/connections.dart' show HomeConnections;

import 'address_text_test.dart' show largest;
import 'connections_test.dart' show asking, atGoogle, atMicrosoft, cloud;
import 'connectors_test.dart' show hey, heyConnector, ticktick;
import 'fixtures.dart' show TestStore, homes;
import 'phone_width_test.dart' show phone;
import 'settings_fixture.dart'
    show back, press, settingsEntry, showSettings, withSettingsRows;

rs.ConnectionView connection(String id, rs.ConnectionState state) =>
    rs.ConnectionView(
      id: id,
      provider: rs.ConnectionProvider.google,
      address: "$id@example.com",
      grants: const [rs.Grant.mail, rs.Grant.calendar],
      revokeAt: "https://myaccount.google.com/connections",
      state: state,
      alsoOn: const [],
    );

rs.ConnectorView connector(
  String id,
  rs.ConnectorStateView state, {
  bool removing = false,
}) => rs.ConnectorView(
  id: id,
  name: ticktick.name,
  host: ticktick.host,
  listed: ticktick.key,
  service: ticktick,
  state: state,
  tools: heyConnector().tools,
  toolGroups: heyConnector().toolGroups,
  removing: removing,
);

const connectionStates = <String, rs.ConnectionState>{
  "connected": rs.ConnectedConnectionState(),
  "broken": rs.BrokenConnectionState(
    why: "Google no longer accepts lexe.bot's access to this account",
  ),
  "disconnected": rs.DisconnectedConnectionState(revoked: true),
  "unrevoked": rs.DisconnectedConnectionState(revoked: false),
};

const connectorStates = <String, rs.ConnectorStateView>{
  "works": rs.ConnectedConnectorStateView(),
  "refused": rs.SignInConnectorStateView(why: "TickTick refused the token"),
  "removed": rs.RemovedConnectorStateView(revoked: true),
  "kept": rs.RemovedConnectorStateView(revoked: false),
};

/// Settings with a row for each connection and connector, by its id, and one
/// to connect a service.
Future<void> showConnections(
  WidgetTester tester, {
  required Size size,
  required double scale,
}) async {
  await phone(tester, size: size);
  final base = cloud(
    const rs.HomeConnectView(
      can: rs.ReadyConnectableView(providers: [atGoogle, atMicrosoft]),
      listed: [hey, ticktick],
    ),
    connections: [
      for (final MapEntry(key: id, value: state) in connectionStates.entries)
        connection(id, state),
    ],
  );
  final home = rs.HomeView(
    id: base.id,
    kind: base.kind,
    name: base.name,
    selected: base.selected,
    state: base.state,
    connections: base.connections,
    connectors: [
      for (final MapEntry(key: id, value: state) in connectorStates.entries)
        connector(id, state),
    ],
    connect: base.connect,
    newChat: base.newChat,
    files: base.files,
    memory: base.memory,
    secrets: base.secrets,
  );
  final t = TestStore()
    ..signIn()
    ..apply(rs.HomesUpdate(homes: [home]))
    ..apply(
      rs.SettingsUpdate(
        settings: withSettingsRows(asking, [
          for (final id in connectionStates.keys)
            rs.SettingsRow(
              item: rs.ConnectionSettingsItem(home: home.id, connection: id),
              label: "Row $id",
            ),
          for (final id in connectorStates.keys)
            rs.SettingsRow(
              item: rs.ConnectorSettingsItem(home: home.id, connector: id),
              label: "Row $id",
            ),
          rs.SettingsRow(
            item: rs.ConnectServiceSettingsItem(homes: [home.id]),
            label: "Row offers",
          ),
        ]),
      ),
    );
  await showSettings(tester, t.store, size: size, scale: scale);
  await press(tester, settingsEntry);
}

/// The lines in `part` that end inside a word, as `before|after`.
List<String> splitWords(WidgetTester tester, Finder part) {
  final split = <String>[];
  final shown = find.descendant(of: part, matching: find.byType(RichText));
  for (final paragraph in tester.renderObjectList<RenderParagraph>(shown)) {
    // A field's label and hint are cut short rather than wrapped.
    if (paragraph.maxLines == 1 ||
        paragraph.overflow == TextOverflow.ellipsis) {
      continue;
    }
    final drawn = paragraph.text.toPlainText(includeSemanticsLabels: false);
    final painter = TextPainter(
      text: paragraph.text,
      textDirection: paragraph.textDirection,
      textScaler: paragraph.textScaler,
      locale: paragraph.locale,
    )..layout(maxWidth: paragraph.constraints.maxWidth);
    for (var start = 0; start < drawn.length;) {
      final end = painter.getLineBoundary(TextPosition(offset: start)).end;
      if (end <= start) {
        start++;
        continue;
      }
      if (end < drawn.length &&
          RegExp(r"^\w\w$").hasMatch(drawn.substring(end - 1, end + 1))) {
        split.add("${drawn.substring(start, end)}|${drawn.substring(end)}");
      }
      start = end;
    }
    painter.dispose();
  }
  return split;
}

void main() {
  for (final size in const [Size(320, 568), Size(390, 844)]) {
    for (final scale in [1.0, largest]) {
      final window = "${size.width.round()} points and $scale×";

      testWidgets("no line of Connections ends inside a word, at $window", (
        tester,
      ) async {
        await showConnections(tester, size: size, scale: scale);
        void check(String place) {
          expect(find.byType(HomeConnections), findsOne, reason: place);
          final split = splitWords(tester, find.byType(HomeConnections));
          expect(split, isEmpty, reason: place);
          expect(tester.takeException(), isNull, reason: place);
        }

        /// Opens the step behind the `index`th `button`, and leaves it.
        Future<void> step(String button, [int index = 0]) async {
          await press(tester, find.text(button).at(index));
          check("$button $index");
          final token = find.text("Use an API token instead");
          if (token.evaluate().isNotEmpty) {
            await press(tester, token);
            check("$button $index by token");
          }
          await press(tester, find.text("Cancel"));
        }

        for (final (id, button) in const [
          ("connected", "Change"),
          ("broken", "Connect again"),
          ("disconnected", null),
          ("unrevoked", null),
          ("works", null),
          ("refused", "Sign in again"),
          ("removed", null),
          ("kept", null),
        ]) {
          await press(tester, find.text("Row $id"));
          check(id);
          for (final heading in ["Reads (1)", "Writes (1)"]) {
            final group = find.text(heading);
            if (group.evaluate().isNotEmpty) await press(tester, group);
          }
          check("$id with its tools");
          if (button != null) await step(button);
          await press(tester, back);
        }

        await press(tester, find.text("Row offers"));
        await press(tester, find.text(homes.first.name));
        check("offers");
        final offers = find.text("Connect").evaluate().length;
        expect(offers, 3);
        for (var i = 0; i < offers; i++) {
          await step("Connect", i);
        }
        await step("Add");
      });

      testWidgets("a tap in a grant's padding ticks it, at $window", (
        tester,
      ) async {
        await showConnections(tester, size: size, scale: scale);
        await press(tester, find.text("Row connected"));
        await press(tester, find.text("Change"));

        final name = find.text("Calendar");
        final row = find.ancestor(of: name, matching: find.byType(InkWell));
        final tick = find.descendant(of: row, matching: find.byType(Checkbox));
        bool ticked() => tester.widget<Checkbox>(tick).value!;
        expect(ticked(), isTrue);
        await tester.ensureVisible(row);
        await tester.pumpAndSettle();
        await tester.tapAt(tester.getTopLeft(row) + const Offset(4, 4));
        await tester.pumpAndSettle();
        expect(ticked(), isFalse);

        // The words go under the tick only where they must.
        final (words, box) = (tester.getRect(name), tester.getRect(tick));
        if (size.width == 320 && scale == largest) {
          expect(words.left, box.left);
          expect(words.top, greaterThanOrEqualTo(box.bottom));
        } else {
          expect(words.left, greaterThan(box.right));
          expect(words.center.dy, closeTo(box.center.dy, 1));
        }
      });
    }
  }
}
