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
        Pays,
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
import 'package:lexe_bot/widget/about.dart'
    show AboutYou, PickerField, ZonePicker;

import 'fake.dart';
import 'fixtures.dart' show TestStore, aboutNothing, sendAsk, unverified;

/// Settings over `store`, in `theme`, opened at what the user set about
/// themselves if `about`.
Widget settingsPage(
  ClientStore store, {
  ThemeData? theme,
  bool about = false,
}) => AppearanceScope(
  appearance: Appearance(ThemeMode.system),
  child: MaterialApp(
    theme: theme ?? LxTheme.light(),
    home: SettingsPage(store: store, onChat: (_) {}, about: about),
  ),
);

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
    final client = app_rs.AppClient.fake(
      scenario: "signed_in",
      pays: Pays.here,
    );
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
  await tester.pumpWidget(settingsPage(store!, theme: theme, about: about));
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

/// The time zone's fields: each one's label, and what it shows, if anything.
List<(String, String?)> zoneFields(WidgetTester tester) => [
  for (final field in tester.widgetList<PickerField>(
    inSection(find.byType(PickerField)),
  ))
    (field.label, field.value),
];

Finder inPicker(Finder finder) =>
    find.descendant(of: find.byType(ZonePicker), matching: finder);

/// Opens the field `label`, searches its page for `search`, and picks
/// `entry`.
Future<void> pickIn(
  WidgetTester tester,
  String label, {
  required String search,
  required String entry,
}) async {
  await tester.tap(inSection(find.widgetWithText(PickerField, label)));
  await tester.pumpAndSettle();
  await tester.enterText(inPicker(find.byType(TextField)), search);
  await tester.pump();
  await tester.tap(inPicker(find.text(entry)));
  await tester.pumpAndSettle();
}

/// The line under the time zone's fields, of the zone `name`.
Matcher clockOf(String name) =>
    matches(RegExp("^It's [A-Z][a-z]+day, \\d+:\\d\\d\\s[AP]M in $name\\.\$"));

/// Whether the section shows a zone's clock.
Finder get clockLine => inSection(find.textContaining(RegExp(r"^It's ")));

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
    expect(find.text("About you"), findsNothing);

    t.apply(
      const SettingsUpdate(
        settings: SettingsView(
          modelFixed: false,
          mode: ApprovalMode.ask,
          send: sendAsk,
          memory: true,
          about: aboutNothing,
          deposit: CheckingDepositView(),
          earlierDeposits: [],
          verification: unverified,
          version: "lexe.bot 0.1.2",
        ),
      ),
    );
    await tester.pump();
    expect(find.text("About you"), findsOne);
    expect(
      find.text(
        "Your agent uses this name and time zone in every chat. You can also "
        "tell your agent to change the name or time zone.",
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
    expect(find.text("A time zone I choose"), findsOne);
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

  testWidgets("the zone: the device's, then a country of one zone at once", (
    tester,
  ) async {
    final (:store, :sent) = await pumpSettings(tester);
    final device = app_rs.localTimeZone()!;

    await tester.tap(find.text("A time zone I choose"));
    await waitFor(tester, () => kept(store).tz == device);
    expect(saves(sent).last, SetAboutIntent(field: TzAboutField(tz: device)));
    expect(inSection(find.text("Time zone saved")), findsOne);

    // The country's page finds it by name.
    await pickIn(tester, "Country", search: "germ", entry: "Germany");
    expect(find.byType(ZonePicker), findsNothing);
    await waitFor(tester, () => kept(store).tz == "Europe/Berlin");
    expect(zoneFields(tester), [("Country", "Germany")]);
    expect(
      tester.widget<Text>(clockLine).data,
      clockOf("Central European Time"),
    );
    expect(inSection(find.text("Time zone saved")), findsOne);

    await tester.tap(find.textContaining("Same as my device"));
    await waitFor(tester, () => kept(store).tz == null);
    expect(saves(sent).last, const SetAboutIntent(field: TzAboutField()));
    expect(zoneFields(tester), isEmpty);
  });

  testWidgets("a country of several zones saves nothing until a place is "
      "picked, which stays shown", (tester) async {
    final (:store, :sent) = await pumpSettings(tester);
    store.dispatch(const SetAboutIntent(field: TzAboutField(tz: "Asia/Tokyo")));
    await waitFor(tester, () => kept(store).tz == "Asia/Tokyo");
    expect(zoneFields(tester), [("Country", "Japan")]);

    await pickIn(
      tester,
      "Country",
      search: "united st",
      entry: "United States",
    );
    expect(saves(sent), hasLength(1));
    expect(zoneFields(tester), [
      ("Country", "United States"),
      ("State or time zone", null),
    ]);
    expect(inSection(find.text("Choose one")), findsOne);
    expect(clockLine, findsNothing);
    expect(inSection(find.text("Time zone saved")), findsNothing);

    // Its page lists the zones by name, then the states.
    await tester.tap(
      inSection(find.widgetWithText(PickerField, "State or time zone")),
    );
    await tester.pumpAndSettle();
    expect(inPicker(find.text("State or time zone")), findsOne);
    expect(inPicker(find.text("By time zone")), findsOne);
    expect(inPicker(find.text("By state")), findsOne);
    await tester.enterText(inPicker(find.byType(TextField)), "tex");
    await tester.pump();
    await tester.tap(inPicker(find.text("Texas")));
    await waitFor(tester, () => kept(store).tz == "America/Chicago");
    expect(
      saves(sent).last,
      const SetAboutIntent(field: TzAboutField(tz: "America/Chicago")),
    );

    // Texas, though its zone alone tells only Central Time.
    expect(zoneFields(tester), [
      ("Country", "United States"),
      ("State or time zone", "Texas"),
    ]);
    expect(tester.widget<Text>(clockLine).data, clockOf("Central Time"));
    expect(inSection(find.text("Time zone saved")), findsOne);
  });

  testWidgets("a saved zone shows its country and place when Settings opens "
      "again", (tester) async {
    final (:store, :sent) = await pumpSettings(tester);
    store.dispatch(const SetAboutIntent(field: TzAboutField(tz: "Asia/Tokyo")));
    await waitFor(tester, () => kept(store).tz == "Asia/Tokyo");
    await pickIn(tester, "Country", search: "canada", entry: "Canada");
    await pickIn(
      tester,
      "Province or territory",
      search: "ont",
      entry: "Ontario",
    );
    await waitFor(tester, () => kept(store).tz == "America/Toronto");
    expect(zoneFields(tester).last, ("Province or territory", "Ontario"));

    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpWidget(settingsPage(store));
    await tester.pumpAndSettle();
    // Of Ontario's zone, which Canada's list doesn't name.
    expect(zoneFields(tester), [
      ("Country", "Canada"),
      ("Province or territory", "Eastern Time"),
    ]);
    expect(tester.widget<Text>(clockLine).data, clockOf("Eastern Time"));
    expect(saves(sent), hasLength(2));
  });

  testWidgets("a zone of no country shows as it is", (tester) async {
    final (:store, sent: _) = await pumpSettings(tester);
    store.dispatch(const SetAboutIntent(field: TzAboutField(tz: "UTC")));
    await waitFor(tester, () => kept(store).tz == "UTC");
    expect(zoneFields(tester), [("Country", "UTC")]);
    expect(tester.widget<Text>(clockLine).data, clockOf("UTC"));

    // First and picked on the countries' page.
    await tester.tap(inSection(find.text("UTC")));
    await tester.pumpAndSettle();
    final first = tester.widget<ListTile>(
      inPicker(find.byType(ListTile)).first,
    );
    expect((first.title! as Text).data, "UTC");
    expect(first.selected, isTrue);
    await tester.tap(inPicker(find.byTooltip("Close")));
    await tester.pumpAndSettle();

    // One the zone database doesn't know, without its clock.
    store.dispatch(
      const SetAboutIntent(field: TzAboutField(tz: "Mars/Olympus_Mons")),
    );
    await waitFor(tester, () => kept(store).tz == "Mars/Olympus_Mons");
    expect(zoneFields(tester), [("Country", "Mars/Olympus_Mons")]);
    expect(clockLine, findsNothing);
  });

  testWidgets("at 390 wide and in dark, a long place and both changes fit, "
      "the fields stacked", (tester) async {
    final (:store, sent: _) = await pumpSettings(
      tester,
      size: const Size(390, 844),
      theme: LxTheme.dark(),
      about: true,
    );
    store.dispatch(
      const SendIntent(text: "Call me Maximiliana, time zone America/Adak"),
    );
    await waitFor(tester, () => kept(store).tz == "America/Adak");
    expect(tester.takeException(), isNull);
    expect(zoneFields(tester), [
      ("Country", "United States"),
      ("State or time zone", "Alaska (western Aleutian Islands)"),
    ]);
    final fields = inSection(find.byType(PickerField));
    expect(
      tester.getTopLeft(fields.last).dy,
      greaterThan(tester.getBottomLeft(fields.first).dy),
    );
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
