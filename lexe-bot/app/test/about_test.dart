// What the user set about themselves, in Settings over the fake, which
// starts with neither set: the name, saved on Done or on leaving its field,
// and the time zone, saved as it is picked.

import 'package:app_rs_dart/ffi/app_rs.dart' as app_rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AboutView,
        ApprovalMode,
        ChangeAuthor,
        ChangeView,
        CheckingDepositView,
        Intent,
        NameAboutField,
        SendIntent,
        SetAboutIntent,
        SettingsUpdate,
        SettingsView,
        TzAboutField;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/about.dart' show agentChanged, city, nameCount;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/about.dart' show AboutYou, ZonePicker;

import 'fake.dart';
import 'fixtures.dart' show TestStore, aboutNothing, sendAsk, unverified;

/// Settings over the fake, `size` big, in `theme`, once the settings are
/// read. Each intent sent is recorded in `sent`.
Future<({ClientStore store, List<Intent> sent})> pumpSettings(
  WidgetTester tester, {
  Size size = const Size(800, 1600),
  ThemeData? theme,
  bool about = false,
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final sent = <Intent>[];
  final store = await tester.runAsync(() async {
    final client = app_rs.AppClient.fake(scenario: "signed_in");
    final store = ClientStore(
      dispatch: (intent) {
        sent.add(intent);
        client.dispatch(intent: intent);
      },
      nextUpdates: client.nextUpdates,
      onClose: () {
        client.close();
        client.dispose();
      },
    );
    addTearDown(store.close);
    await until(() => store.settings.value != null);
    return store;
  });
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: theme ?? LxTheme.light(),
        home: SettingsPage(store: store!, onChat: (_) {}, about: about),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (store: store, sent: sent);
}

/// What the user set about themselves, as the store has it.
AboutView kept(ClientStore store) => store.settings.value!.about;

/// The intents that set what the user set about themselves.
List<SetAboutIntent> saves(List<Intent> sent) =>
    sent.whereType<SetAboutIntent>().toList();

Finder inSection(Finder finder) =>
    find.descendant(of: find.byType(AboutYou), matching: finder);

Finder get nameField => inSection(find.byType(TextField));

String fieldText(WidgetTester tester) =>
    tester.widget<TextField>(nameField).controller!.text;

Future<void> type(WidgetTester tester, String text) async {
  await tester.enterText(nameField, text);
  await tester.pump();
}

void main() {
  testWidgets("absent until the settings come, then with neither set", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    await tester.pumpWidget(
      AppearanceScope(
        appearance: Appearance(ThemeMode.system),
        child: MaterialApp(
          theme: LxTheme.light(),
          home: SettingsPage(store: t.store, onChat: (_) {}),
        ),
      ),
    );
    expect(find.text("ABOUT YOU"), findsNothing);

    t.apply(
      const SettingsUpdate(
        settings: SettingsView(
          mode: ApprovalMode.ask,
          send: sendAsk,
          memory: true,
          about: aboutNothing,
          deposit: CheckingDepositView(),
          earlierDeposits: [],
          verification: unverified,
        ),
      ),
    );
    await tester.pump();
    expect(find.text("ABOUT YOU"), findsOne);
    expect(
      find.text(
        "Your agent goes by these in every chat. You can also tell it to "
        "change them.",
      ),
      findsOne,
    );
    final field = tester.widget<TextField>(nameField);
    expect(field.controller!.text, "");
    expect(field.decoration!.labelText, "Name");
    expect(field.decoration!.hintText, "What should your agent call you?");
    final device = app_rs.localTimeZone();
    final same = device == null
        ? "Same as my device"
        : "Same as my device (${city(device)} now)";
    expect(find.text(same), findsOne);
    expect(find.text("One I choose"), findsOne);
    final group = tester.widget<RadioGroup<bool>>(
      inSection(find.byType(RadioGroup<bool>)),
    );
    expect(group.groupValue, isFalse);
  });

  testWidgets("the name saves on Done or on leaving the field, on one line, "
      "once", (tester) async {
    final (:store, :sent) = await pumpSettings(tester);

    await type(tester, "  Robert \t Lee ");
    expect(saves(sent), isEmpty);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await waitFor(tester, () => kept(store).name == "Robert Lee");
    expect(saves(sent), [
      const SetAboutIntent(field: NameAboutField(name: "Robert Lee")),
    ]);
    expect(fieldText(tester), "Robert Lee");
    expect(inSection(find.text("Name saved")), findsOne);
    expect(kept(store).nameChanged?.by, ChangeAuthor.user);

    // Typing hides what was saved; leaving the field saves.
    await tester.showKeyboard(nameField);
    await type(tester, "Rob");
    expect(inSection(find.text("Name saved")), findsNothing);
    FocusManager.instance.primaryFocus!.unfocus();
    await waitFor(tester, () => kept(store).name == "Rob");
    expect(saves(sent), hasLength(2));

    // An empty field clears it.
    await tester.showKeyboard(nameField);
    await type(tester, "");
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await waitFor(tester, () => kept(store).name == null);
    expect(fieldText(tester), "");
  });

  testWidgets("the count shows from 80%, and past the limit nothing saves", (
    tester,
  ) async {
    final (store: _, :sent) = await pumpSettings(tester);
    await type(tester, "a" * 47);
    expect(inSection(find.textContaining(" of 60")), findsNothing);
    await type(tester, "a" * 48);
    expect(inSection(find.text("48 of 60")), findsOne);
    final long = "a" * 61;
    await type(tester, long);
    expect(inSection(find.text("61 of 60, 1 over")), findsOne);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pump();
    expect(saves(sent), isEmpty);
    expect(fieldText(tester), long);
  });

  testWidgets("the user's edit stays as the agent changes the name; saved, "
      "the user's wins", (tester) async {
    final (:store, sent: _) = await pumpSettings(tester);
    await type(tester, "Nicky");

    // The fake's agent takes "call me" to set the name.
    store.dispatch(const SendIntent(text: "Call me Robert"));
    await waitFor(tester, () => kept(store).name == "Robert");
    expect(fieldText(tester), "Nicky");
    expect(
      inSection(
        find.textContaining(
          RegExp(r"^Your agent changed the name today at .*[AP]M\.$"),
        ),
      ),
      findsOne,
    );

    await tester.testTextInput.receiveAction(TextInputAction.done);
    await waitFor(tester, () => kept(store).name == "Nicky");
    expect(inSection(find.textContaining("Your agent changed")), findsNothing);
  });

  testWidgets("the zone: the device's, or one picked from a searchable list", (
    tester,
  ) async {
    final (:store, :sent) = await pumpSettings(tester);
    final device = app_rs.localTimeZone()!;

    await tester.tap(find.text("One I choose"));
    await waitFor(tester, () => kept(store).tz == device);
    expect(saves(sent).last, SetAboutIntent(field: TzAboutField(tz: device)));
    expect(inSection(find.text(device)), findsOne);
    expect(inSection(find.text("Time zone saved")), findsOne);

    // The row opens the list, which finds a zone by its city.
    await tester.tap(inSection(find.text(device)));
    await tester.pumpAndSettle();
    expect(find.byType(ZonePicker), findsOne);
    await tester.enterText(
      find.descendant(
        of: find.byType(ZonePicker),
        matching: find.byType(TextField),
      ),
      "tokyo",
    );
    await tester.pump();
    await tester.tap(find.text("Asia/Tokyo"));
    await waitFor(tester, () => kept(store).tz == "Asia/Tokyo");
    expect(find.byType(ZonePicker), findsNothing);
    expect(inSection(find.text("Tokyo")), findsOne);

    await tester.tap(find.textContaining("Same as my device"));
    await waitFor(tester, () => kept(store).tz == null);
    expect(saves(sent).last, const SetAboutIntent(field: TzAboutField()));
    expect(inSection(find.text("Asia/Tokyo")), findsNothing);
  });

  testWidgets("a zone this device doesn't list still shows, by name", (
    tester,
  ) async {
    final (:store, sent: _) = await pumpSettings(tester);
    store.dispatch(
      const SetAboutIntent(field: TzAboutField(tz: "Mars/Olympus_Mons")),
    );
    await waitFor(tester, () => kept(store).tz == "Mars/Olympus_Mons");
    expect(inSection(find.text("Olympus Mons")), findsOne);

    await tester.tap(inSection(find.text("Mars/Olympus_Mons")));
    await tester.pumpAndSettle();
    final first = tester.widget<ListTile>(
      find
          .descendant(
            of: find.byType(ZonePicker),
            matching: find.byType(ListTile),
          )
          .first,
    );
    expect((first.subtitle! as Text).data, "Mars/Olympus_Mons");
    expect(first.selected, isTrue);
  });

  testWidgets("at 390 wide and in dark, a long zone and both changes fit", (
    tester,
  ) async {
    final (:store, sent: _) = await pumpSettings(
      tester,
      size: const Size(390, 844),
      theme: LxTheme.dark(),
      about: true,
    );
    store.dispatch(
      const SendIntent(
        text: "Call me Maximiliana, time zone America/Argentina/Buenos_Aires",
      ),
    );
    await waitFor(
      tester,
      () => kept(store).tz == "America/Argentina/Buenos_Aires",
    );
    expect(tester.takeException(), isNull);
    expect(inSection(find.text("Buenos Aires, Argentina")), findsOne);
    expect(
      inSection(find.textContaining("Your agent changed")),
      findsNWidgets(2),
    );
    expect(nameField.hitTestable(), findsOne);
  });

  test("the words: a zone's city, the name's count, the agent's change", () {
    expect(city("America/New_York"), "New York");
    expect(city("America/Argentina/Buenos_Aires"), "Buenos Aires, Argentina");
    expect(city("UTC"), "UTC");

    expect(nameCount("a" * 47, 60), isNull);
    expect(nameCount("  Zoë \t ${"a" * 44} ", 60), (
      line: "48 of 60",
      over: false,
    ));
    expect(nameCount("🫖" * 61, 60), (line: "61 of 60, 1 over", over: true));

    final now = DateTime(2026, 11, 26, 18);
    final afternoon = DateTime(2026, 11, 26, 15, 12).millisecondsSinceEpoch;
    final before = DateTime(2026, 11, 12, 9, 14).millisecondsSinceEpoch;
    expect(
      agentChanged(
        "time zone",
        ChangeView(by: ChangeAuthor.agent, at: afternoon),
        now: now,
      ),
      matches(
        RegExp(r"^Your agent changed the time zone today at 3:12\sPM\.$"),
      ),
    );
    expect(
      agentChanged(
        "name",
        ChangeView(by: ChangeAuthor.agent, at: before),
        now: now,
      ),
      matches(RegExp(r"^Your agent changed the name on Nov 12, 9:14\sAM\.$")),
    );
    expect(
      agentChanged(
        "name",
        ChangeView(by: ChangeAuthor.user, at: afternoon),
        now: now,
      ),
      isNull,
    );
    expect(agentChanged("name", null), isNull);
  });
}
