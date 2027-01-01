// Email addresses and host names, wrapped between their parts in the app's
// font. These tests live apart from the others because the font stays loaded.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/connectors.dart' show removeLine;
import 'package:lexe_bot/style.dart' show Fonts;
import 'package:lexe_bot/widget/components.dart' show AddressText;

import 'connectors_test.dart' as connectors show show;
import 'connectors_test.dart' show hey, heyConnector, home, ticktick;
import 'email_setting_test.dart' show account;
import 'fixtures.dart' show TestStore, homes;
import 'phone_width_test.dart' show phone;
import 'settings_fixture.dart'
    show back, overviewSettings, press, settingsEntry, showSettings;
import 'verification_test.dart' show enclaves, verification, verified;

const address = "firstname.lastname+newsletters@mail.example-company.co.uk";

/// The iPhone's largest text.
const largest = 3.12;

/// The words on each line that `paragraph` draws.
List<String> linesOf(RenderParagraph paragraph) {
  final painter = TextPainter(
    text: paragraph.text,
    textDirection: paragraph.textDirection,
    textScaler: paragraph.textScaler,
    locale: paragraph.locale,
  )..layout(maxWidth: paragraph.constraints.maxWidth);
  addTearDown(painter.dispose);
  final drawn = paragraph.text.toPlainText(includeSemanticsLabels: false);
  final lines = <String>[];
  for (var start = 0; start < drawn.length;) {
    if (drawn[start] == "\n") {
      start++;
      continue;
    }
    final line = painter.getLineBoundary(TextPosition(offset: start));
    expect(line.end, greaterThan(start));
    lines.add(line.textInside(drawn).replaceAll(RegExp(r"[\u200b\u2060]"), ""));
    start = line.end;
  }
  return lines;
}

double sizeOf(RenderParagraph paragraph) =>
    paragraph.textScaler.scale(paragraph.text.style!.fontSize!);

/// Checks that each line of `label` that ends inside `name`, an address or a
/// host, ends where one of its parts does.
void expectPartsWhole(List<String> lines, String label, String name) {
  expect(
    lines.join().replaceAll(" ", ""),
    label.replaceAll(" ", ""),
    reason: "$lines",
  );
  final start = label.replaceAll(" ", "").indexOf(name);
  final at = name.indexOf("@");
  var end = -start;
  for (final line in lines) {
    end += line.replaceAll(" ", "").length;
    if (end <= 0 || end >= name.length) continue;
    final (before, after) = (name[end - 1], name[end]);
    expect(
      end <= at
          ? ".+_-".contains(before)
          : "@-".contains(before) || after == ".",
      isTrue,
      reason: "“$before” / “$after” in $lines",
    );
    expect(after, isNot("@"), reason: "$lines");
  }
  expect(lines, everyElement(matches(RegExp("[a-z0-9]"))), reason: "$lines");
}

/// Draws an [AddressText] `width` points wide and returns its paragraph.
Future<RenderParagraph> draw(
  WidgetTester tester,
  String label, {
  required double width,
  String? host,
  double scale = largest,
  double size = Fonts.size200,
}) async {
  await phone(tester);
  await tester.pumpWidget(
    MaterialApp(
      home: MediaQuery(
        data: MediaQueryData(textScaler: TextScaler.linear(scale)),
        child: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: width,
            child: AddressText(
              label,
              host: host,
              style: Fonts.of(Brightness.light).fontUI.copyWith(fontSize: size),
            ),
          ),
        ),
      ),
    ),
  );
  expect(find.bySemanticsLabel(label), findsOne);
  return tester.renderObject<RenderParagraph>(find.text(label));
}

/// A store whose cloud home keeps HEY as the test address and TickTick, and
/// has an account at the same address to connect again.
TestStore connected() {
  final cloud = home(
    connectors: [
      rs.ConnectorView(
        id: "c1",
        name: address,
        host: hey.host,
        listed: hey.key,
        service: hey,
        state: const rs.ConnectedConnectorStateView(),
        tools: heyConnector().tools,
        toolGroups: const [],
        removing: false,
      ),
      rs.ConnectorView(
        id: "c2",
        name: ticktick.name,
        host: ticktick.host,
        listed: ticktick.key,
        service: ticktick,
        state: const rs.ConnectedConnectorStateView(),
        tools: heyConnector().tools,
        toolGroups: const [],
        removing: false,
      ),
    ],
  );
  return TestStore()
    ..signIn()
    ..apply(
      rs.SessionUpdate(
        session: rs.ReadySessionView(account: account(email: address)),
      ),
    )
    ..apply(
      rs.HomesUpdate(
        homes: [
          rs.HomeView(
            id: cloud.id,
            kind: cloud.kind,
            name: cloud.name,
            selected: cloud.selected,
            state: cloud.state,
            connections: const [
              rs.ConnectionView(
                id: "google",
                provider: rs.ConnectionProvider.google,
                address: address,
                grants: [rs.Grant.mail],
                state: rs.BrokenConnectionState(why: "Access expired"),
                alsoOn: [],
              ),
            ],
            connectors: cloud.connectors,
            connect: const rs.HomeConnectView(
              can: rs.ReadyConnectableView(
                providers: [
                  rs.ConnectableProvider(
                    provider: rs.ConnectionProvider.google,
                    grants: [rs.Grant.mail],
                  ),
                ],
              ),
              listed: [hey, ticktick],
            ),
            newChat: cloud.newChat,
            files: cloud.files,
            memory: cloud.memory,
            secrets: cloud.secrets,
          ),
        ],
      ),
    )
    ..apply(
      overviewSettings(
        verification: verification(enclaves: enclaves()),
        rows: const [
          rs.SettingsRow(
            item: rs.ConnectionSettingsItem(
              home: "cloud",
              connection: "google",
            ),
            label: address,
            value: "Mail",
          ),
          rs.SettingsRow(
            item: rs.ConnectorSettingsItem(home: "cloud", connector: "c1"),
            label: address,
            value: "Mail, calendar and to-dos",
          ),
          rs.SettingsRow(
            item: rs.ConnectorSettingsItem(home: "cloud", connector: "c2"),
            label: "TickTick",
          ),
          rs.SettingsRow(item: rs.EmailSettingsItem(), label: "Email"),
          rs.SettingsRow(
            item: rs.VerificationSettingsItem(),
            label: "What this device checked",
          ),
        ],
      ),
    );
}

/// The Settings row that opens `item`.
Finder rowOf(rs.SettingsItem item) => find.byKey(switch (item) {
  rs.ConnectionSettingsItem(:final home, :final connection) => ValueKey<Object>(
    (rs.ConnectionSettingsItem, home, connection),
  ),
  rs.ConnectorSettingsItem(:final home, :final connector) => ValueKey<Object>((
    rs.ConnectorSettingsItem,
    home,
    connector,
  )),
  _ => throw ArgumentError.value(item),
});

void main() {
  for (final width in [390.0, 320.0]) {
    for (final scale in [1.0, largest]) {
      testWidgets("every place breaks an address between its parts at $width "
          "points and $scale×", (tester) async {
        final size = Size(width, 844);
        await phone(tester, size: size);
        final t = connected();
        await showSettings(tester, t.store, size: size, scale: scale);
        await press(tester, settingsEntry);

        /// Checks the lines of `label`'s `index`th paragraph.
        RenderParagraph check(
          String place,
          String label, {
          String name = address,
          int index = 0,
        }) {
          final target = find.text(label).at(index);
          final paragraph = tester.renderObject<RenderParagraph>(target);
          final lines = linesOf(paragraph);
          final drawn = sizeOf(paragraph);
          final standard = paragraph.text.style!.fontSize!;
          printOnFailure("$place: $drawn, $lines");
          expectPartsWhole(lines, label, name);
          expect(find.bySemanticsLabel(RegExp(RegExp.escape(label))), findsAny);
          if (scale == 1) {
            expect(drawn, standard, reason: place);
          } else {
            expect(
              drawn,
              greaterThanOrEqualTo(Fonts.size200 * scale * 0.75),
              reason: place,
            );
          }
          return paragraph;
        }

        check("overview", address);
        await press(
          tester,
          rowOf(
            const rs.ConnectionSettingsItem(
              home: "cloud",
              connection: "google",
            ),
          ),
        );
        final heading = check("heading", address);
        expect(heading.size.height, lessThan(width == 390 ? 422 : 568));
        if (scale == 1) expect(heading.size.height, 84);
        check("account", address, index: 1);
        await press(tester, find.text("Connect again"));
        check("step", "Connect $address again");

        await press(tester, back);
        await press(
          tester,
          rowOf(const rs.ConnectorSettingsItem(home: "cloud", connector: "c1")),
        );
        check("service", address, index: 1);
        check("its host", "mcp.hey.com · 2 tools", name: "mcp.hey.com");

        await press(tester, back);
        await press(
          tester,
          rowOf(const rs.ConnectorSettingsItem(home: "cloud", connector: "c2")),
        );
        const host = "mcp.ticktick.com";
        final summary = check("host", "$host · 2 tools", name: host);
        if (scale == 1) expect(linesOf(summary), ["$host · 2 tools"]);
        await press(tester, back);
        await press(tester, find.text("Email"));
        check("email", address);

        await press(tester, back);
        await press(tester, find.text("What this device checked"));
        check(
          "host in Verification",
          verified.first,
          name: "router-0.tinfoil.sh",
        );
        expect(tester.takeException(), isNull);
      });
    }
  }

  testWidgets("the dialog that disconnects a service breaks its host before a "
      "dot", (tester) async {
    await phone(tester);
    tester.platformDispatcher.textScaleFactorTestValue = largest;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final connector = heyConnector(service: ticktick);
    await connectors.show(tester, home(connectors: [connector]), width: 320);
    // Tall enough for the whole dialog.
    tester.view.physicalSize = const Size(320, 2400);
    await press(tester, find.text("Disconnect"));
    final line = removeLine(connector);
    final paragraph = tester.renderObject<RenderParagraph>(find.text(line));
    expectPartsWhole(linesOf(paragraph), line, ticktick.host);
    expect(tester.takeException(), isNull);
  });

  testWidgets("a dialog that scrolls can show an address", (tester) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: AlertDialog(scrollable: true, content: AddressText(address)),
      ),
    );
    expect(tester.takeException(), isNull);
    expect(find.text(address), findsOne);
  });

  testWidgets("a service's step breaks its host before a dot", (tester) async {
    const size = Size(320, 844);
    await phone(tester, size: size);
    final t = TestStore()
      ..signIn()
      ..apply(rs.HomesUpdate(homes: [home()]))
      ..apply(
        overviewSettings(
          rows: [
            rs.SettingsRow(
              item: rs.ConnectServiceSettingsItem(homes: [homes.first.id]),
              label: "Connect a service",
            ),
          ],
        ),
      );
    await showSettings(tester, t.store, size: size, scale: largest);
    await press(tester, settingsEntry);
    await press(tester, find.text("Connect a service"));
    await press(tester, find.text(homes.first.name));
    await press(tester, find.text("Connect").last);
    const label = "mcp.ticktick.com, run by TickTick";
    final paragraph = tester.renderObject<RenderParagraph>(find.text(label));
    expectPartsWhole(linesOf(paragraph), label, "mcp.ticktick.com");
  });

  testWidgets("a short address keeps its size and a line where it fits", (
    tester,
  ) async {
    const short = "alex@example.com";
    for (final (width, lines) in [
      (460.0, [short]),
      (324.0, ["alex@example", ".com"]),
      (212.0, ["alex@", "example", ".com"]),
    ]) {
      final paragraph = await draw(tester, short, width: width);
      expect(linesOf(paragraph), lines);
      expect(sizeOf(paragraph), Fonts.size200 * largest);
    }
  });

  testWidgets("the type shrinks only as far as the longest part needs", (
    tester,
  ) async {
    final body = Fonts.size200 * largest;
    final wide = await draw(tester, address, width: 324);
    expect(sizeOf(wide), body);
    final narrow = await draw(tester, address, width: 230);
    expect(sizeOf(narrow), inInclusiveRange(body * 0.75, body - 1));
    expect(linesOf(narrow), contains("newsletters@"));
    for (final paragraph in [wide, narrow]) {
      expectPartsWhole(linesOf(paragraph), address, address);
    }
  });

  testWidgets("a part too long at the smallest type fills its lines", (
    tester,
  ) async {
    const local = "averyveryverylonglocalpartwithoutseparators@";
    for (final width in [324.0, 254.0, 212.0]) {
      for (final size in [Fonts.size200, Fonts.size600]) {
        final paragraph = await draw(
          tester,
          "${local}example.com",
          width: width,
          size: size,
        );
        expect(
          sizeOf(paragraph),
          closeTo(Fonts.size200 * largest * 0.75, 0.01),
        );
        final lines = linesOf(paragraph);
        expect(lines.join(), "${local}example.com");
        expect(lines, everyElement(isNot(startsWith("@"))));
        // The part starts the first line, and only its last piece is short.
        final pieces = lines.takeWhile((line) => !line.contains("@")).toList();
        final shortest = pieces
            .map((line) => line.length)
            .reduce((a, b) => a < b ? a : b);
        expect(shortest * 15, greaterThan(width - 40), reason: "$lines");
      }
    }
  });

  testWidgets("a host too long for its line follows an address's rules", (
    tester,
  ) async {
    const host = "connectors.example-company.co.uk";
    for (final width in [324.0, 212.0]) {
      final label = "$host · 12 tools";
      final paragraph = await draw(tester, label, host: host, width: width);
      expectPartsWhole(linesOf(paragraph), label, host);
    }
  });
}
