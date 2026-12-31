import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/models.dart' show modelsCaption;
import 'package:lexe_bot/route/add_computer.dart' show AddComputerPage;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/route/settings.dart'
    show SettingsButton, openSettings, openVerification;
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme;
import 'package:lexe_bot/widget/chats.dart' show ChatsList;
import 'package:lexe_bot/widget/homes.dart' show HomeTile;
import 'package:lexe_bot/widget/memory.dart' show HomeMemory;

import 'fixtures.dart' show TestStore, homes;
import 'readable_text.dart' show expectReadableText;
import 'routines_test.dart' show routine;
import 'settings_fixture.dart' show overviewSettings;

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
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(dark ? ThemeMode.dark : ThemeMode.light),
      child: MaterialApp(
        theme: dark ? LxTheme.dark() : LxTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(
            context,
          ).copyWith(textScaler: TextScaler.linear(scale)),
          child: child!,
        ),
        home: Scaffold(
          body: Builder(
            builder: (context) => SettingsButton(
              store: t.store,
              onPressed: () => unawaited(
                open == null
                    ? openSettings(context, t.store, onChat: (_) {})
                    : open(context, t),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

Future<void> press(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pumpAndSettle();
  await tester.tap(target);
  await tester.pumpAndSettle();
}

final settingsEntry = find.byType(SettingsButton);
final back = find.widgetWithText(TextButton, "Settings");

Finder row(String text) =>
    find.ancestor(of: find.text(text), matching: find.byType(InkWell)).first;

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

rs.HomeView picturedHome(rs.HomeView home, {bool connected = false}) =>
    rs.HomeView(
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
                ],
              ),
            )
          : home.connect,
      newChat: home.newChat,
      files: home.files,
      memory: home.id == "laptop"
          ? rs.MemoryView(
              text: savedNote,
              entries: const [rs.MemoryEntryView(id: "m", text: savedNote)],
              len: savedNote.length,
              maxLen: 8000,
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

void main() {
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
}
