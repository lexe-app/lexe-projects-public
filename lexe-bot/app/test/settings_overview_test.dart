import 'dart:ui' show CheckedState;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/models.dart' show modelsCaption;
import 'package:lexe_bot/route/add_computer.dart' show AddComputerPage;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/route/settings.dart'
    show openSettings, openVerification;
import 'package:lexe_bot/style.dart' show LxIcons, LxPalette, LxTheme, Space;
import 'package:lexe_bot/widget/chats.dart' show ChatsList;
import 'package:lexe_bot/widget/components.dart' show InCard, WholeWords;
import 'package:lexe_bot/widget/homes.dart' show HomeTile;
import 'package:lexe_bot/widget/memory.dart' show HomeMemory;

import 'email_setting_test.dart' show account, hint;
import 'fixtures.dart' show TestStore, homeAt, homes;
import 'phone_width_test.dart' show phone;
import 'privacy_test.dart' show prefs;
import 'readable_text.dart' show expectReadableText;
import 'routines_test.dart' show routine;
import 'settings_fixture.dart'
    show back, overviewSettings, press, row, settingsEntry, showSettings;

typedef Open = Future<void> Function(BuildContext, TestStore);

const pictured = [
  rs.SettingsCard(
    kind: rs.SettingsCardKind.agent,
    title: "Agent",
    rows: [
      rs.SettingsRow(
        item: rs.ModelSettingsItem(),
        label: "Model for new chats",
        value: "Last used · A model with a long name",
      ),
      rs.SettingsRow(
        item: rs.EffortSettingsItem(levels: ["low", "high"]),
        label: "Effort for new chats",
        value: "Last used · High",
      ),
      rs.SettingsRow(
        item: rs.ApprovalSettingsItem(),
        label: "Before it changes things",
        value: "Ask me first",
      ),
      rs.SettingsRow(
        item: rs.SendingSettingsItem(),
        label: "Send mail and invites",
      ),
      rs.SettingsRow(item: rs.MemorySettingsItem(), label: "Memory"),
      rs.SettingsRow(item: rs.PrivacySettingsItem(), label: "Privacy"),
      rs.SettingsRow(item: rs.BotsAndRoutinesSettingsItem(), label: "Routines"),
    ],
  ),
  rs.SettingsCard(
    kind: rs.SettingsCardKind.you,
    title: "You",
    rows: [
      rs.SettingsRow(item: rs.NameSettingsItem(), label: "Name"),
      rs.SettingsRow(item: rs.TimeZoneSettingsItem(), label: "Time zone"),
    ],
  ),
  rs.SettingsCard(
    kind: rs.SettingsCardKind.connections,
    title: "Connections",
    rows: [
      rs.SettingsRow(
        item: rs.ConnectionSettingsItem(home: "cloud", connection: "google"),
        label: "Google account",
      ),
      rs.SettingsRow(
        item: rs.ConnectorSettingsItem(home: "laptop", connector: "calendar"),
        label: "Calendar",
      ),
      rs.SettingsRow(
        item: rs.ConnectServiceSettingsItem(homes: ["cloud", "laptop"]),
        label: "Connect a service",
      ),
    ],
  ),
  rs.SettingsCard(
    kind: rs.SettingsCardKind.homes,
    title: "Homes",
    rows: [
      rs.SettingsRow(
        item: rs.HomeSettingsItem(home: "cloud"),
        label: "Cloud",
      ),
      rs.SettingsRow(
        item: rs.HomeSettingsItem(home: "laptop"),
        label: "Work laptop",
      ),
      rs.SettingsRow(
        item: rs.AddComputerSettingsItem(),
        label: "Add a computer",
      ),
    ],
  ),
  rs.SettingsCard(
    kind: rs.SettingsCardKind.account,
    title: "Account",
    rows: [
      rs.SettingsRow(
        item: rs.RecoveryCodeSettingsItem(),
        label: "Recovery code",
      ),
      rs.SettingsRow(item: rs.EmailSettingsItem(), label: "Email"),
      rs.SettingsRow(item: rs.PasswordSettingsItem(), label: "Password"),
      rs.SettingsRow(
        item: rs.AccountNumberSettingsItem(),
        label: "Account number",
      ),
      rs.SettingsRow(
        item: rs.CreditsSettingsItem(
          balance: rs.SettingsCreditBalance(tier: "Plan", left: 15345),
        ),
        label: "Credits",
      ),
      rs.SettingsRow(
        item: rs.SharedLinksSettingsItem(count: 2),
        label: "Shared links",
      ),
      rs.SettingsRow(item: rs.LockSettingsItem(), label: "Lock"),
      rs.SettingsRow(item: rs.SignOutSettingsItem(), label: "Sign out"),
      rs.SettingsRow(
        item: rs.DeleteAccountSettingsItem(),
        label: "Delete account",
      ),
    ],
  ),
  rs.SettingsCard(
    kind: rs.SettingsCardKind.thisDevice,
    title: "This device",
    rows: [
      rs.SettingsRow(item: rs.AppearanceSettingsItem(), label: "Appearance"),
      rs.SettingsRow(item: rs.SendWithSettingsItem(), label: "Send with"),
      rs.SettingsRow(
        item: rs.NotificationsSettingsItem(),
        label: "Notifications",
      ),
      rs.SettingsRow(
        item: rs.CopiesOfFilesSettingsItem(),
        label: "Copies of files",
      ),
      rs.SettingsRow(
        item: rs.KeepBrowserUnlockedSettingsItem(on_: true),
        label: "Keep this browser unlocked",
      ),
      rs.SettingsRow(
        item: rs.MacDownloadSettingsItem(),
        label: "Get lexe.bot for Mac",
      ),
      rs.SettingsRow(
        item: rs.ShareFeedbackSettingsItem(),
        label: "Share feedback",
      ),
    ],
  ),
  rs.SettingsCard(
    kind: rs.SettingsCardKind.verification,
    title: "Verification",
    rows: [
      rs.SettingsRow(
        item: rs.VerificationSettingsItem(),
        label: "What this device checked",
      ),
    ],
  ),
];

const desktopOrder = [
  "Model for new chats",
  "Effort for new chats",
  "Before it changes things",
  "Send mail and invites",
  "Memory",
  "Privacy",
  "Routines",
  "Name",
  "Time zone",
  "Google account",
  "Calendar",
  "Connect a service",
  "Cloud",
  "Work laptop",
  "Add a computer",
  "Recovery code",
  "Email",
  "Password",
  "Account number",
  "Credits",
  "Shared links",
  "Lock",
  "Sign out",
  "Delete account",
  "Appearance",
  "Copies of files",
  "What this device checked",
];

const email = rs.SettingsAttention(
  label: "Check your email address",
  target: rs.EmailSettingsAttentionTarget(),
);

const warningDestinations = <(rs.SettingsAttentionTarget, String)>[
  (rs.RecoveryCodeSettingsAttentionTarget(), "Replace recovery code"),
  (
    rs.ConnectionSettingsAttentionTarget(home: "cloud", connection: "google"),
    "First Google account",
  ),
  (
    rs.ConnectorSettingsAttentionTarget(home: "laptop", connector: "calendar"),
    "On Work laptop",
  ),
  (rs.RoutineKeySettingsAttentionTarget(routine: "r"), "Water the plants"),
  (rs.HomeSandboxSettingsAttentionTarget(home: "laptop"), "Unavailable"),
  (
    rs.HomeUpdateSettingsAttentionTarget(home: "laptop"),
    "then try connecting again",
  ),
];

final warnings = [
  for (final (index, (target, _)) in warningDestinations.indexed)
    rs.SettingsAttention(label: "Warning ${index + 1}", target: target),
];

final detailLabels = desktopOrder.where(
  (label) =>
      !{"Account number", "Lock", "Sign out", "Delete account"}.contains(label),
);

Future<void> show(
  WidgetTester tester,
  TestStore t, {
  Size size = const Size(1190, 796),
  double scale = 1,
  bool dark = false,
  Open? open,
}) => showSettings(
  tester,
  t.store,
  size: size,
  scale: scale,
  theme: dark ? LxTheme.dark() : LxTheme.light(),
  open: open == null ? null : (context) => open(context, t),
);

List<String> orderedRows() => [
  for (final element
      in find
          .descendant(
            of: find.byType(SingleChildScrollView),
            matching: find.byType(InkWell),
          )
          .evaluate())
    for (final child
        in find
            .descendant(
              of: find.byWidget(element.widget),
              matching: find.byType(Text),
            )
            .evaluate()
            .take(1))
      (child.widget as Text).data!,
];

const savedNote = "My plants need water on Mondays.";

const cardDetails = [
  "Name",
  "Time zone",
  "Model for new chats",
  "Effort for new chats",
  "Before it changes things",
  "Send mail and invites",
  "Privacy",
  "Appearance",
  "Copies of files",
  "Email",
  "Recovery code",
  "Password",
  "Memory",
];

rs.HomeView picturedHome(
  rs.HomeView home, {
  bool connected = false,
  bool cloudMemory = false,
}) => rs.HomeView(
  id: home.id,
  kind: home.kind,
  name: home.name,
  selected: home.selected,
  connections: home.id == "cloud"
      ? [
          rs.ConnectionView(
            id: "google",
            provider: rs.ConnectionProvider.google,
            address: "First Google account",
            grants: [rs.Grant.mail],
            state: connected
                ? const rs.ConnectedConnectionState()
                : const rs.BrokenConnectionState(why: "Access expired"),
            alsoOn: [],
          ),
        ]
      : const [],
  connectors: home.id == "laptop"
      ? const [
          rs.ConnectorView(
            id: "calendar",
            name: "Calendar",
            host: "calendar.invalid",
            state: rs.SignInConnectorStateView(why: "Access expired"),
            tools: [],
            toolGroups: [],
            removing: false,
          ),
        ]
      : const [],
  connect: home.id == "cloud"
      ? const rs.HomeConnectView(
          can: rs.ReadyConnectableView(
            providers: [
              rs.ConnectableProvider(
                provider: rs.ConnectionProvider.google,
                grants: [rs.Grant.mail, rs.Grant.calendar],
              ),
              rs.ConnectableProvider(
                provider: rs.ConnectionProvider.dropbox,
                grants: [rs.Grant.files],
              ),
            ],
          ),
          listed: [
            rs.ListedConnectorView(
              key: "ticktick",
              name: "TickTick",
              host: "mcp.ticktick.com",
              runBy: "TickTick",
              what: "Tasks",
            ),
          ],
        )
      : home.connect,
  newChat: home.newChat,
  files: home.files,
  memory: home.id == "laptop" || cloudMemory
      ? rs.MemoryView(
          text: savedNote,
          entries: const [rs.MemoryEntryView(id: "m", text: savedNote)],
          len: savedNote.length,
          maxLen: 8000,
          canEdit: cloudMemory,
        )
      : home.memory,
  secrets: home.secrets,
  state: home.state,
  sandbox: home.id == "laptop"
      ? const rs.OffSandboxView(why: "Unavailable", asks: ["Run a command"])
      : null,
);

TestStore picturedStore({List<rs.SettingsAttention> attention = const []}) =>
    TestStore()
      ..signIn()
      ..apply(rs.HomesUpdate(homes: homes.map(picturedHome).toList()))
      ..apply(rs.RoutinesUpdate(routines: [routine()]))
      ..apply(overviewSettings(cards: pictured, attention: attention));

/// Checks the laid-out content of the current route at phone width.
void expectDetailFits(WidgetTester tester, Finder page, String label) {
  expect(page, findsOne, reason: label);
  final boxes = find.descendant(
    of: page,
    matching: find.byElementPredicate(
      (element) => element is RenderObjectElement,
    ),
  );
  expect(tester.takeException(), isNull, reason: label);
  for (final element in boxes.evaluate()) {
    if (element.renderObject case final RenderBox box when box.hasSize) {
      expect(
        box.size.width,
        lessThanOrEqualTo(320),
        reason: "$label, ${element.widget}",
      );
    }
  }
}

/// Checks rendered lines, including content below the fold on a Settings page.
void expectWholeWords(WidgetTester tester, String page) {
  final words = RegExp(r"[\p{L}\p{M}\p{N}]+", unicode: true);
  final faults = <String>[];
  for (final paragraph in tester.renderObjectList<RenderParagraph>(
    find.byType(RichText),
  )) {
    final text = paragraph.text.toPlainText(includeSemanticsLabels: false);
    if (paragraph.didExceedMaxLines || text.endsWith("…")) {
      faults.add('Shortened "$text"');
    }
    for (final word in words.allMatches(text)) {
      final lines = paragraph
          .getBoxesForSelection(
            TextSelection(baseOffset: word.start, extentOffset: word.end),
          )
          .map((box) => box.top.round())
          .toSet();
      if (lines.length > 1) {
        faults.add('Split "${word.group(0)}" in "$text"');
      }
    }
  }
  expect(faults, isEmpty, reason: page);
}

List<String> addressLines(RenderParagraph paragraph, List<String> pieces) {
  final width = paragraph.constraints.maxWidth;
  final painter = TextPainter(
    text: paragraph.text,
    textDirection: paragraph.textDirection,
    textScaler: paragraph.textScaler,
    locale: paragraph.locale,
  )..layout(maxWidth: width);
  addTearDown(painter.dispose);

  final drawn = paragraph.text.toPlainText(includeSemanticsLabels: false);
  final breaks = <int>[0];
  for (final piece in pieces) {
    breaks.add(breaks.last + piece.length);
  }
  final lines = <String>[];
  var plainEnd = 0;
  for (var offset = 0; offset < drawn.length;) {
    if (drawn[offset] == "\n") {
      offset++;
      continue;
    }
    final line = painter.getLineBoundary(TextPosition(offset: offset));
    expect(line.end, greaterThan(offset));
    expect(line.start, offset);
    final text = line
        .textInside(drawn)
        .replaceAll(RegExp(r'[\n\u200b\u2060]'), '');
    lines.add(text);
    final plainStart = plainEnd;
    plainEnd += text.length;
    offset = line.end;
    if (breaks.contains(plainEnd)) continue;

    // A forced break is allowed when this piece starts the line and is too wide.
    final pieceIndex = breaks.indexWhere((end) => end > plainEnd) - 1;
    expect(plainStart, greaterThanOrEqualTo(breaks[pieceIndex]), reason: text);
    final piece = TextPainter(
      text: TextSpan(text: pieces[pieceIndex], style: paragraph.text.style),
      textDirection: paragraph.textDirection,
      textScaler: paragraph.textScaler,
      locale: paragraph.locale,
    )..layout();
    expect(piece.width, greaterThan(width), reason: text);
    piece.dispose();
  }
  expect(lines.join(), pieces.join());
  expect(paragraph.didExceedMaxLines, isFalse);
  expect(
    painter.computeLineMetrics().map((line) => line.width),
    everyElement(lessThanOrEqualTo(width)),
  );
  return lines;
}

void expectPadding(
  WidgetTester tester,
  String label,
  Map<String, double> padding,
) {
  final target = find.widgetWithText(OutlinedButton, label).first;
  final button = tester.getRect(target);
  final words = tester.getRect(
    find.descendant(of: target, matching: find.text(label)),
  );
  expect(button.height, greaterThanOrEqualTo(44), reason: label);
  final above = words.top - button.top;
  expect(above, closeTo(button.bottom - words.bottom, 0.1), reason: label);
  expect(above, closeTo(padding.putIfAbsent(label, () => above), 0.1));
}

void main() {
  testWidgets("Cloud has one card edge and no selection tint; its links "
      "have chevrons and 44-point targets", (tester) async {
    final t = picturedStore();
    await show(tester, t, size: const Size(390, 844));
    await press(tester, settingsEntry);
    await press(tester, row("Cloud"));
    final tile = find.byType(HomeTile);
    expect(tester.widget<HomeTile>(tile).home.selected, isTrue);
    expect(find.text("On"), findsOne);
    expect(
      find.descendant(
        of: tile,
        matching: find.byWidgetPredicate((w) => w is ListTile && w.selected),
      ),
      findsNothing,
    );
    final glyph = find.descendant(
      of: tile,
      matching: find.byIcon(LxIcons.cloud),
    );
    final name = find.descendant(of: tile, matching: find.text("Cloud"));
    final state = find.descendant(of: tile, matching: find.text("Asleep"));
    final edge = tester.getTopLeft(glyph).dx;
    expect(
      tester.getTopLeft(name).dx,
      tester.getTopRight(glyph).dx + Space.s200,
    );
    expect(tester.getTopRight(state).dx, tester.getTopRight(tile).dx);
    for (final label in ["New chats go here", "Secrets", "Connections"]) {
      expect(tester.getTopLeft(find.text(label)).dx, edge, reason: label);
    }
    for (final button in ["Wake now", "Add a secret"]) {
      expect(
        tester.getTopLeft(find.widgetWithText(OutlinedButton, button)).dx,
        edge,
        reason: button,
      );
    }

    Finder link(String label) {
      final target = row(label);
      expect(tester.getSize(target).height, greaterThanOrEqualTo(44));
      expect(
        find.descendant(
          of: target,
          matching: find.byIcon(LxIcons.chevronRight),
        ),
        findsOne,
      );
      return target;
    }

    await press(tester, link("Connections"));
    expect(find.text("Connections on Cloud"), findsOne);
    await press(tester, back);
    await press(tester, back);
    await press(tester, row("Memory"));
    expect(tester.getTopLeft(find.text("About Cloud")).dx, edge);
    await press(tester, link("About Cloud"));
    expect(find.byType(HomeTile), findsOne);
  });

  testWidgets("account is iconless on the same edge as service and add", (
    tester,
  ) async {
    await show(tester, picturedStore(), size: const Size(390, 844));
    await press(tester, settingsEntry);
    Finder icons(String label) =>
        find.descendant(of: row(label), matching: find.byType(Icon));
    final edge = tester.getTopLeft(find.text("Google account")).dx;
    for (final (label, leading) in [
      ("Google account", null),
      ("Calendar", LxIcons.plug),
      ("Connect a service", LxIcons.add),
    ]) {
      expect(tester.getTopLeft(find.text(label)).dx, edge);
      expect(tester.widgetList<Icon>(icons(label)).map((icon) => icon.icon), [
        ?leading,
        LxIcons.chevronRight,
      ]);
    }
  });

  for (final (size, insets) in const [
    (Size(390, 844), FakeViewPadding(top: 47, bottom: 34)),
    (Size(320, 568), FakeViewPadding(top: 20)),
  ]) {
    for (final scale in [1.0, 3.12]) {
      testWidgets(
        "Email's buttons are on the first screen, over what an email is for, "
        "at $size and $scale text",
        (tester) async {
          await phone(tester, size: size);
          tester.view.padding = insets;
          for (final (address, buttons) in const [
            (null, ["Add"]),
            ("user@example.com", ["Change", "Remove"]),
          ]) {
            final t = TestStore()
              ..signIn()
              ..apply(overviewSettings(cards: pictured))
              ..apply(
                rs.SessionUpdate(
                  session: rs.ReadySessionView(
                    account: account(email: address),
                  ),
                ),
              );
            await showSettings(tester, t.store, size: size, scale: scale);
            await press(tester, settingsEntry);
            await press(tester, row("Email"));

            final faces = [
              for (final label in buttons)
                find.widgetWithText(OutlinedButton, label),
            ];
            for (final face in faces) {
              expect(face.hitTestable(), findsOne);
              expect(
                tester.getRect(face).bottom,
                lessThan(size.height - insets.bottom),
              );
            }
            expect(
              tester.getRect(faces.first).top,
              tester.getRect(find.text(address ?? "None")).bottom + Space.s300,
            );
            expect(
              tester.getRect(find.text(hint)).top,
              tester.getRect(faces.last).bottom + Space.s300,
            );
          }
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }
  }

  for (final width in [390.0, 320.0]) {
    for (final scale in [1.0, 3.118]) {
      testWidgets(
        "Settings wraps account addresses at $width points and $scale×",
        (tester) async {
          final size = Size(width, 844);
          await phone(tester, size: size);
          const accounts = [
            (["user@", "example", ".com"], "Mail, Drive"),
            (
              [
                "firstname.",
                "lastname+",
                "newsletters@",
                "mail",
                ".example-",
                "company",
                ".co",
                ".uk",
              ],
              "Files",
            ),
          ];
          final t = TestStore()
            ..signIn()
            ..apply(
              overviewSettings(
                cards: [
                  ...pictured.where(
                    (card) => card.kind != rs.SettingsCardKind.connections,
                  ),
                  rs.SettingsCard(
                    kind: rs.SettingsCardKind.connections,
                    title: "Connections",
                    rows: [
                      for (final (index, (pieces, services))
                          in accounts.indexed)
                        rs.SettingsRow(
                          item: rs.ConnectionSettingsItem(
                            home: "cloud",
                            connection: "$index",
                          ),
                          label: pieces.join(),
                          value: services,
                        ),
                      const rs.SettingsRow(
                        item: rs.ConnectServiceSettingsItem(homes: ["cloud"]),
                        label: "Connect a service",
                      ),
                    ],
                  ),
                ],
              ),
            );
          await show(tester, t, size: size, scale: scale);
          await press(tester, settingsEntry);
          final connect = find.text("Connect a service");
          await tester.ensureVisible(connect);
          await tester.pumpAndSettle();
          final connectText = tester.renderObject<RenderParagraph>(connect);
          final connectEdge = tester.getTopLeft(connect).dx;
          double fontSize(RenderParagraph text) =>
              text.textScaler.scale(text.text.style!.fontSize!);

          for (final (index, (pieces, services)) in accounts.indexed) {
            final row = find.byKey(
              ValueKey<Object>((rs.ConnectionSettingsItem, "cloud", "$index")),
            );
            expect(row, findsOne);
            await tester.ensureVisible(row);
            await tester.pumpAndSettle();
            final address = pieces.join();
            final label = find.text(address);
            final service = find.text(services);
            expect(label.hitTestable(), findsOne);
            expect(find.bySemanticsLabel("$address, $services"), findsOne);

            final paragraph = tester.renderObject<RenderParagraph>(label);
            final lines = addressLines(paragraph, pieces);
            // Only a part too wide for its line makes the type smaller.
            final shrinks = width == 320 && scale > 1 && index == 1;
            expect(
              fontSize(paragraph),
              shrinks
                  ? inInclusiveRange(
                      fontSize(connectText) * 0.75,
                      fontSize(connectText) - 1,
                    )
                  : fontSize(connectText),
            );
            if (!shrinks) {
              expect(
                fontSize(paragraph),
                greaterThanOrEqualTo(
                  fontSize(tester.renderObject<RenderParagraph>(service)),
                ),
              );
            }
            if (scale == 1) {
              expect(tester.getTopLeft(label).dx, connectEdge);
              if (index == 0) expect(lines, [address]);
            }
            if (width == 390 && scale > 1 && index == 0) {
              expect(
                lines,
                anyOf(equals([address]), equals(["user@", "example.com"])),
              );
            }
          }
          expect(tester.takeException(), isNull);
        },
        variant: const TargetPlatformVariant({TargetPlatform.iOS}),
      );
    }
  }

  testWidgets("values end at the chevron or start below the label", (
    tester,
  ) async {
    const model = "Last used · A model with a long name";
    const effort = "Last used · High";
    final t = picturedStore();
    for (final (width, scale) in [(390.0, 1.0), (320.0, 1.0), (390.0, 3.118)]) {
      await show(tester, t, size: Size(width, 844), scale: scale);
      await press(tester, settingsEntry);
      for (final (label, value) in [
        ("Model for new chats", model),
        ("Effort for new chats", effort),
      ]) {
        final box = tester.getRect(find.text(value));
        if (width == 390 && scale == 1) {
          final chevron = find.descendant(
            of: row(label),
            matching: find.byIcon(LxIcons.chevronRight),
          );
          final text = tester.renderObject<RenderParagraph>(find.text(value));
          expect(box.right, tester.getRect(chevron).left - Space.s200);
          expect(text.textAlign, TextAlign.end);
        } else {
          final name = tester.getRect(find.text(label));
          expect(box.left, name.left);
          expect(box.top, greaterThanOrEqualTo(name.bottom));
        }
      }
    }
  });

  testWidgets(
    "desktop Settings leaves a gutter before the scrollbar",
    (tester) async {
      await show(tester, picturedStore());
      await press(tester, settingsEntry);
      final viewport = tester.getRect(find.byType(SingleChildScrollView));
      final card = tester.getRect(
        find.byKey(const ValueKey(rs.SettingsCardKind.account)),
      );
      expect(viewport.right - card.right, greaterThanOrEqualTo(Space.s400));
    },
    variant: const TargetPlatformVariant({TargetPlatform.macOS}),
  );

  testWidgets("the overview names a chosen zone as the detail does", (
    tester,
  ) async {
    const zone = "America/Los_Angeles";
    final t = TestStore()
      ..signIn()
      ..apply(
        overviewSettings(
          about: const rs.AboutView(maxNameChars: 60, tz: zone),
          rows: const [
            rs.SettingsRow(
              item: rs.TimeZoneSettingsItem(zone: zone),
              label: "Time zone",
            ),
          ],
        ),
      );
    await show(tester, t);
    await press(tester, settingsEntry);
    expect(find.text("Pacific Time"), findsOne);
    await press(tester, row("Time zone"));
    expect(
      find.textContaining(RegExp(r"^It's .* in Pacific Time\.$")),
      findsOne,
    );
  });

  testWidgets("Verification explains who can read chats outside a TEE", (
    tester,
  ) async {
    final t = TestStore()
      ..signIn()
      ..apply(
        rs.HomesUpdate(
          homes: [
            homeAt(rs.HomeKind.cloud, rs.PrivacyLevelView.zdr, enforces: true),
          ],
        ),
      )
      ..apply(overviewSettings(cards: pictured, privacy: prefs(locked: false)));
    await show(tester, t);
    await press(tester, settingsEntry);
    await press(tester, row("What this device checked"));
    expect(
      find.text(
        "These model checks apply to TEE models. "
        "The model’s host can read the chat when it runs outside a TEE.",
      ),
      findsOne,
    );
  });

  for (final dark in [false, true]) {
    testWidgets(
      "detail cards keep readable text in ${dark ? 'dark' : 'light'}",
      (tester) async {
        final t = TestStore()
          ..signIn()
          ..apply(
            rs.HomesUpdate(
              homes: [
                homeAt(
                  rs.HomeKind.cloud,
                  rs.PrivacyLevelView.tee,
                  enforces: true,
                ),
              ],
            ),
          )
          ..apply(overviewSettings(cards: pictured, privacy: prefs()));
        await show(tester, t, dark: dark);
        await press(tester, settingsEntry);
        for (final label in cardDetails) {
          await press(tester, row(label));
          final cards = find.byType(InCard);
          expect(cards, findsWidgets, reason: label);
          final heading = find.byWidgetPredicate(
            (w) => w is WholeWords && w.text == label,
          );
          expect(heading, findsOne, reason: label);
          expect(
            find.descendant(of: cards, matching: heading),
            findsNothing,
            reason: label,
          );
          if (label == "Memory") {
            expect(
              find.descendant(of: cards, matching: find.byType(Switch)),
              findsOne,
            );
          }
          expectReadableText(tester);
          await press(tester, back);
        }
      },
    );
  }

  testWidgets(
    "Change starts with the existing grants and sends only the chosen grants",
    (tester) async {
      final t = TestStore()
        ..signIn()
        ..apply(
          rs.HomesUpdate(
            homes: [picturedHome(homes.first, connected: true), homes.last],
          ),
        )
        ..apply(overviewSettings(cards: pictured));
      await show(tester, t);
      await press(tester, settingsEntry);
      await press(tester, row("Google account"));
      await press(tester, find.text("Change"));
      Finder grant(String name) => find.descendant(
        of: find
            .ancestor(of: find.text(name), matching: find.byType(Row))
            .first,
        matching: find.byType(Checkbox),
      );
      final mail = grant("Mail");
      final calendar = grant("Calendar");
      expect(tester.widget<Checkbox>(mail).value, isTrue);
      expect(tester.widget<Checkbox>(calendar).value, isFalse);
      await press(tester, calendar);
      await press(tester, mail);
      await press(tester, find.text("Agree and continue"));
      expect(t.dispatched.whereType<rs.ConnectIntent>().single.grants, [
        rs.Grant.calendar,
      ]);
    },
  );

  for (final (mode, p) in [
    (ThemeMode.light, LxPalette.light),
    (ThemeMode.dark, LxPalette.dark),
  ]) {
    testWidgets(
      "desktop cards and keyboard order follow the projection in ${mode.name}",
      (tester) async {
        final t = TestStore()
          ..signIn()
          ..apply(
            overviewSettings(
              cards: pictured,
              about: const rs.AboutView(
                maxNameChars: 60,
                tz: "America/Los_Angeles",
              ),
            ),
          );
        await show(tester, t, dark: mode == ThemeMode.dark);
        await press(tester, settingsEntry);
        expect(orderedRows(), desktopOrder);
        expectReadableText(tester);
        expect(find.text("Plan · 15,345 left"), findsOne);
        expect(find.text("2 links"), findsOne);
        expect(
          tester.getTopLeft(find.text("Account")).dx,
          greaterThan(tester.getTopLeft(find.text("Agent")).dx),
        );
        expect(
          tester.getTopLeft(find.text("Account")).dy,
          tester.getTopLeft(find.text("Agent")).dy,
        );

        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pump();
        for (final label in desktopOrder) {
          await tester.sendKeyEvent(LogicalKeyboardKey.tab);
          await tester.pumpAndSettle();
          expect(
            tester.widget<InkWell>(row(label)).focusNode!.hasFocus,
            isTrue,
            reason: label,
          );
        }

        await press(tester, row("Name"));
        final field = find.byType(TextField);
        final placeholder = find.text(
          "What should your agent call you?",
          findRichText: true,
        );
        expect(
          tester.widget<RichText>(placeholder).text.style!.color,
          p.fgSecondary,
        );
        expectReadableText(tester);
        await tester.enterText(field, "Robert");
        await tester.pumpAndSettle();
        expect(
          tester.widget<EditableText>(find.byType(EditableText)).style.color,
          p.foreground,
        );
        await press(tester, back);

        await press(tester, row("Time zone"));
        expect(
          find.textContaining(RegExp(r"^It's .* in Pacific Time\.$")),
          findsOne,
        );
        expectReadableText(tester);
      },
    );
  }

  testWidgets("both Back actions restore scroll and the opening row's focus", (
    tester,
  ) async {
    final t = TestStore()
      ..signIn()
      ..apply(overviewSettings(cards: pictured));
    await show(tester, t, size: const Size(390, 844));
    await press(tester, settingsEntry);
    final opening = row("Copies of files");
    for (final systemBack in [false, true]) {
      await tester.ensureVisible(opening);
      await tester.pumpAndSettle();
      final before = tester.getRect(opening);
      await press(tester, opening);
      expect(back, findsOne);
      if (systemBack) {
        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
      } else {
        await press(tester, back);
      }
      expect(tester.widget<InkWell>(opening).focusNode!.hasFocus, isTrue);
      expect(tester.getRect(opening), before);
    }
  });

  testWidgets("each option detail announces one checked choice", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(LexeBotApp(store: picturedStore().store));
    await press(tester, settingsEntry);
    for (final (label, count, selected) in [
      ("Time zone", 2, startsWith("Same as my device")),
      ("Before it changes things", 2, equals("Ask me first")),
      ("Send mail and invites", 2, equals("Ask me first")),
      ("Appearance", 3, equals("System")),
      ("Copies of files", 4, equals("Up to 100 MB")),
    ]) {
      await press(tester, row(label));
      final radios = find.byWidgetPredicate((w) => w is RawRadio);
      expect(radios, findsNWidgets(count));
      expect(
        [
          for (var i = 0; i < count; i++)
            if (tester.getSemantics(radios.at(i)).flagsCollection.isChecked ==
                CheckedState.isTrue)
              tester.getSemantics(radios.at(i)).getSemanticsData().label,
        ],
        [selected],
      );
      await press(tester, back);
    }
    semantics.dispose();
  });

  testWidgets(
    "desktop Escape closes the menu, detail and overview in order",
    (tester) async {
      tester.view.physicalSize =
          const Size(1190, 796) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      await tester.pumpWidget(LexeBotApp(store: picturedStore().store));

      Future<void> escape() async {
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await tester.pumpAndSettle();
      }

      await press(tester, settingsEntry);
      final credits = row("Credits");
      await press(tester, credits);
      expect(find.byType(CreditsPage), findsOne);
      await escape();
      expect(find.byType(CreditsPage), findsNothing);
      expect(
        tester.widget<InkWell>(credits).focusNode!.hasPrimaryFocus,
        isTrue,
      );

      final opener = row("Model for new chats");
      await press(tester, opener);
      await press(tester, find.byType(DropdownButton<String>));
      expect(find.text(modelsCaption).hitTestable(), findsOne);

      await escape();
      expect(find.text(modelsCaption).hitTestable(), findsNothing);
      expect(back, findsOne);
      await escape();
      expect(back, findsNothing);
      expect(tester.widget<InkWell>(opener).focusNode!.hasPrimaryFocus, isTrue);
      await escape();
      expect(find.byType(ChatsList), findsOne);
      expect(settingsEntry, findsOne);
      expect(find.text("Back to chats"), findsNothing);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.macOS,
      TargetPlatform.linux,
    }),
  );

  testWidgets("platform-specific rows and the three closed gates stay out", (
    tester,
  ) async {
    const gated = ["Privacy", "Effort for new chats", "Shared links"];
    final cards = [
      for (final card in pictured)
        rs.SettingsCard(
          kind: card.kind,
          title: card.title,
          rows: card.rows.where((row) => !gated.contains(row.label)).toList(),
        ),
    ];
    final t = TestStore()
      ..signIn()
      ..apply(overviewSettings(cards: cards));
    await show(tester, t);
    await press(tester, settingsEntry);
    expect(
      orderedRows(),
      desktopOrder.where((label) => !gated.contains(label)),
    );
  });

  testWidgets(
    "each projected detail row opens a page and returns to Settings",
    (tester) async {
      final t = TestStore()
        ..signIn()
        ..apply(overviewSettings(cards: pictured));
      await show(tester, t, size: const Size(1190, 920));
      await press(tester, settingsEntry);
      for (final label in detailLabels) {
        final opener = row(label);
        await press(tester, opener);
        if (label == "Credits") {
          expect(find.byType(CreditsPage), findsOne);
          await press(tester, find.byTooltip("Close"));
        } else {
          expect(back, findsOne, reason: label);
          expect(find.text(label), findsWidgets, reason: label);
          if (label == "Add a computer") {
            expect(find.byType(AddComputerPage), findsOne);
          }
          await press(tester, back);
        }
        expect(
          tester.widget<InkWell>(opener).focusNode!.hasFocus,
          isTrue,
          reason: label,
        );
      }
      await press(tester, row("Sign out"));
      expect(find.text("Sign out of this device?"), findsOne);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await press(tester, row("Delete account"));
      expect(find.text("Delete your account"), findsOne);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await press(tester, row("Account number"));
      await press(tester, row("Lock"));
      expect(t.dispatched.last, const rs.LockIntent());
    },
  );

  testWidgets(
    "the warning opens Email and the same live list controls the Chats dot",
    (tester) async {
      final semantics = tester.ensureSemantics();
      final t = TestStore()
        ..signIn()
        ..apply(overviewSettings(cards: pictured, attention: [email]));
      final badge = find.descendant(
        of: settingsEntry,
        matching: find.byType(Badge),
      );
      await show(tester, t);
      expect(tester.widget<Badge>(badge).isLabelVisible, isTrue);
      expect(find.bySemanticsLabel(RegExp("Needs your attention")), findsOne);
      await press(tester, settingsEntry);
      expect(orderedRows().first, email.label);
      await press(tester, row(email.label));
      expect(find.text("Email"), findsOne);
      expect(back, findsOne);
      t.apply(overviewSettings(cards: pictured));
      await press(tester, back);
      expect(find.text(email.label), findsNothing);
      await press(tester, find.text("Back to chats"));
      expect(tester.widget<Badge>(badge).isLabelVisible, isFalse);
      expect(
        find.bySemanticsLabel(RegExp("Needs your attention")),
        findsNothing,
      );
      semantics.dispose();
    },
  );

  testWidgets(
    "memory opened for a specific home offers pairing and no writes",
    (tester) async {
      final t = TestStore()
        ..signIn()
        ..apply(rs.HomesUpdate(homes: homes.map(picturedHome).toList()))
        ..apply(overviewSettings(cards: pictured));
      await show(
        tester,
        t,
        open: (context, t) =>
            openSettings(context, t.store, onChat: (_) {}, memoryOf: "laptop"),
      );
      await press(tester, settingsEntry);
      final memory = find.byWidgetPredicate(
        (w) => w is HomeMemory && w.home.id == "laptop",
      );
      expect(tester.widget<HomeMemory>(memory).reveal, isTrue);
      expect(find.text("Pair with Work laptop").hitTestable(), findsOne);
      expect(find.text(savedNote), findsOne);
      expect(find.text("Add a memory"), findsNothing);
      expect(find.text("Clear memory"), findsNothing);
    },
  );

  testWidgets("each warning names the control or home that needs attention", (
    tester,
  ) async {
    final t = picturedStore(attention: warnings);
    await show(tester, t);
    await press(tester, settingsEntry);
    for (final (index, warning) in warnings.indexed) {
      await press(tester, row(warning.label));
      expect(back, findsOne);
      expect(
        find.textContaining(warningDestinations[index].$2, findRichText: true),
        findsWidgets,
      );
      t.apply(
        overviewSettings(
          cards: pictured,
          attention: warnings.skip(index + 1).toList(),
        ),
      );
      await press(tester, back);
      expect(find.text(warning.label), findsNothing);
    }
  });

  for (final (index, (label, open)) in <(String, Open)>[
    (
      "Work laptop",
      (context, t) =>
          openSettings(context, t.store, onChat: (_) {}, homeOf: "laptop"),
    ),
    (
      "Shared links",
      (context, t) =>
          openSettings(context, t.store, onChat: (_) {}, sharedLinks: true),
    ),
    (
      "You",
      (context, t) =>
          openSettings(context, t.store, onChat: (_) {}, about: true),
    ),
    (
      "Verification",
      (context, t) =>
          openSettings(context, t.store, onChat: (_) {}, verification: true),
    ),
    ("Verification", (context, t) => openVerification(context, t.store)),
    (
      "Privacy",
      (context, t) =>
          openSettings(context, t.store, onChat: (_) {}, privacy: true),
    ),
    (
      "Email",
      (context, t) =>
          openSettings(context, t.store, onChat: (_) {}, email: true),
    ),
  ].indexed) {
    testWidgets("Settings link for $label opens its destination ($index)", (
      tester,
    ) async {
      final t = TestStore()
        ..signIn()
        ..apply(overviewSettings(cards: pictured));
      await show(tester, t, open: open);
      await press(tester, settingsEntry);
      expect(find.text(label).hitTestable(), findsWidgets);
      if (label == "You") {
        expect(find.text("Name").hitTestable(), findsOne);
      } else {
        expect(back, findsOne);
      }
      if (label == "Work laptop") expect(find.byType(HomeTile), findsOne);
    });
  }

  for (final dark in [false, true]) {
    for (final scale in [1.0, 3.1]) {
      testWidgets(
        "overview, details and warnings at 320 points and $scale× in "
        "${dark ? 'dark' : 'light'} mode",
        (tester) async {
          final attention = [email, ...warnings];
          final t = picturedStore(attention: attention);
          await show(
            tester,
            t,
            size: const Size(320, 844),
            dark: dark,
            scale: scale,
          );
          await press(tester, settingsEntry);
          expect(orderedRows(), [
            for (final warning in attention) warning.label,
            ...desktopOrder.take(26),
            "Share feedback",
            desktopOrder.last,
          ]);
          for (final label in orderedRows()) {
            final rect = tester.getRect(row(label));
            expect(rect.height, greaterThanOrEqualTo(44), reason: label);
            expect(rect.right, lessThanOrEqualTo(320), reason: label);
          }
          expect(tester.takeException(), isNull);
          for (final label in [
            ...detailLabels,
            for (final warning in attention) warning.label,
          ]) {
            await press(tester, row(label));
            if (label == "Credits") {
              expectDetailFits(tester, find.byType(CreditsPage), label);
              await press(tester, find.byTooltip("Close"));
            } else {
              final page = find.ancestor(
                of: back,
                matching: find.byType(Scaffold),
              );
              expectDetailFits(tester, page, label);
              await press(tester, back);
            }
          }
        },
        variant: const TargetPlatformVariant({
          TargetPlatform.android,
          TargetPlatform.iOS,
        }),
      );
    }
  }

  testWidgets("outlined actions keep their padding and Settings keeps whole "
      "words at both phone widths and text sizes", (tester) async {
    final semantics = tester.ensureSemantics();
    final t = picturedStore()
      ..apply(
        rs.HomesUpdate(
          homes: [
            picturedHome(homes.first, connected: true, cloudMemory: true),
            picturedHome(homes.last),
          ],
        ),
      );
    final padding = <String, double>{};
    for (final width in [390.0, 320.0]) {
      final size = Size(width, 844);
      await phone(tester, size: size);
      for (final scale in [1.0, 3.118]) {
        await show(tester, t, size: size, scale: scale);
        await press(tester, settingsEntry);
        expectWholeWords(tester, "Overview at $width × $scale");
        for (final (label, buttons) in [
          ("Cloud", ["Wake now", "Add a secret"]),
          ("Memory", ["Add a memory"]),
          ("Google account", ["Change", "Disconnect"]),
          ("Connect a service", ["Connect"]),
        ]) {
          await press(tester, row(label));
          expectWholeWords(tester, "$label at $width × $scale");
          if (label == "Cloud" && width == 320 && scale == 3.118) {
            final tile = find.byType(HomeTile);
            final glyph = tester.getRect(
              find.descendant(of: tile, matching: find.byIcon(LxIcons.cloud)),
            );
            final name = tester.getRect(
              find.descendant(of: tile, matching: find.text("Cloud")),
            );
            final state = tester.getRect(find.text("Asleep"));
            expect(glyph.center.dy, closeTo(name.center.dy, 1));
            expect(state.left, name.left);
            expect(state.top, greaterThanOrEqualTo(name.bottom));
          }
          if (label == "Connect a service") {
            await press(tester, row("Cloud"));
            expectWholeWords(tester, "Providers on Cloud at $width × $scale");
          }
          for (final button in buttons) {
            expectPadding(tester, button, padding);
          }
          if (label == "Memory" && scale == 1) {
            for (final action in ["Edit", "Delete"]) {
              final button = find.widgetWithText(TextButton, action);
              await tester.ensureVisible(button);
              await tester.pumpAndSettle();
              final node = tester.getSemantics(find.bySemanticsLabel(action));
              expect(
                node.rect.height,
                greaterThanOrEqualTo(44),
                reason: action,
              );
            }
          }
          await press(tester, back);
          if (label == "Connect a service") await press(tester, back);
        }
      }
    }
    semantics.dispose();
  }, variant: const TargetPlatformVariant({TargetPlatform.iOS}));
}
