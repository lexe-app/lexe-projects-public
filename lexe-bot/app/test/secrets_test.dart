// The secrets a cloud home keeps, in Settings over the fake, with the cloud
// home asleep: the list and the machine home's line, a refusal by its
// field, a save that wakes the home and leaves no value in the widget tree
// from the moment the client has it, the sites for requests or pages, the
// home's refusal over an empty value, a delete once asked, and the card of
// a secret typed into a page. Once the home wakes and says it takes one, a
// secret's edit: of its uses and sites alone, refused by its field, one
// form at a time with the one that adds, and on a phone its buttons under
// the secret's words.

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ChatSummary,
        DeleteSecretIntent,
        HomeView,
        Intent,
        OpenChatIntent,
        Pays,
        PutSecretIntent,
        SecretUseView,
        SetSecretUsesIntent,
        ToolCallBlockContent,
        WakeIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/secrets.dart' show HomeSecrets;

import 'fake.dart';

/// A value typed in the form, which nothing holds once the client has it.
const String value = "not-a-real-secret-0000";

/// The line under the use "Typed into a page".
const String pageLine =
    "lexe.bot types the secret into a field for your agent, only on the sites "
    "you name. Your agent doesn't see the secret, but a command it runs could "
    "read the secret from the browser afterwards.";

/// Settings over the fake's `scenario`, `width` wide and tall enough to
/// build all of it, once the cloud home's secrets are read. Each intent sent
/// is recorded in `sent`.
Future<({ClientStore store, List<Intent> sent})> pumpSettings(
  WidgetTester tester, {
  String scenario = "secrets_kept",
  double width = 800,
}) async {
  final size = Size(width, 9600);
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final sent = <Intent>[];
  final store = await tester.runAsync(() async {
    final client = AppClient.fake(scenario: scenario, pays: Pays.here);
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
    await until(
      () =>
          store.homes.value.length == 2 &&
          home(store, "Cloud").secrets.kept.isNotEmpty,
    );
    return store;
  });
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: SettingsPage(store: store!, onChat: (_) {}),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (store: store, sent: sent);
}

HomeView home(ClientStore store, String name) =>
    store.homes.value.firstWhere((home) => home.name == name);

/// The secrets block of the home named `name`.
Finder block(String name) => find.byWidgetPredicate(
  (widget) => widget is HomeSecrets && widget.home.name == name,
);

Finder inCloud(Finder finder) =>
    find.descendant(of: block("Cloud"), matching: finder);

/// The field labelled `label` in the cloud home's form.
Finder field(String label) => inCloud(
  find.byWidgetPredicate(
    (widget) => widget is TextField && widget.decoration?.labelText == label,
  ),
);

/// The button labelled `label` in the cloud home's block, of whatever kind.
Finder button(String label) => inCloud(
  find.ancestor(
    of: find.text(label),
    matching: find.bySubtype<ButtonStyleButton>(),
  ),
);

Future<void> press(WidgetTester tester, String label) async {
  await tester.tap(button(label).first);
  await tester.pumpAndSettle();
}

Future<void> type(WidgetTester tester, String label, String text) async {
  await tester.enterText(field(label), text);
  await tester.pump();
}

/// The text of each field in the widget tree.
List<String> held(WidgetTester tester) => [
  for (final editable in tester.widgetList<EditableText>(
    find.byType(EditableText),
  ))
    editable.controller.text,
];

/// The button labelled `label` in the row of the cloud home's secret
/// `name`, the nearest row around its name.
Finder rowButton(String name, String label) => find.descendant(
  of: find
      .ancestor(of: inCloud(find.text(name)), matching: find.byType(Row))
      .first,
  matching: find.ancestor(
    of: find.text(label),
    matching: find.bySubtype<ButtonStyleButton>(),
  ),
);

/// Whether each use the cloud home's form offers is ticked, in order.
List<bool?> ticked(WidgetTester tester) => [
  for (final tile in tester.widgetList<CheckboxListTile>(
    inCloud(find.byType(CheckboxListTile)),
  ))
    tile.value,
];

/// Wakes the cloud home, and draws until it says it takes an edit.
Future<void> wake(WidgetTester tester, ClientStore store) async {
  store.dispatch(WakeIntent(home: home(store, "Cloud").id));
  await drawUntil(
    tester,
    () => home(store, "Cloud").secrets.setsUses,
    what: "the home taking an edit",
  );
  await tester.pumpAndSettle();
}

/// The names the cloud home's list shows, in order.
List<String> listed(WidgetTester tester) => [
  for (final secret
      in tester.widget<HomeSecrets>(block("Cloud")).home.secrets.kept)
    secret.name,
];

void main() {
  testWidgets("the list: each secret's name and uses while the home "
      "sleeps, and the machine home's one line", (tester) async {
    final (:store, sent: _) = await pumpSettings(tester);

    expect(home(store, "Cloud").state, isA<AsleepHomeState>());
    expect(inCloud(find.text("Secrets")), findsOne);
    expect(inCloud(find.text("deploy-key")), findsOne);
    expect(inCloud(find.text("In programs on the computer")), findsOne);
    expect(inCloud(find.text("weather-key")), findsOne);
    expect(inCloud(find.text("In requests to api.weather.example")), findsOne);
    expect(inCloud(find.text("shop-password")), findsOne);
    expect(inCloud(find.text("In pages on accounts.shop.example")), findsOne);
    expect(button("Delete"), findsNWidgets(3));
    expect(
      find.descendant(
        of: block("Work laptop"),
        matching: find.text("Only Cloud keeps secrets."),
      ),
      findsOne,
    );
    expect(
      find.descendant(
        of: block("Work laptop"),
        matching: find.byType(TextField),
      ),
      findsNothing,
    );
  });

  testWidgets("a refusal shows by its field; a save lets go of the value "
      "while it wakes the home, then closes the form", (tester) async {
    final (:store, :sent) = await pumpSettings(tester);

    await press(tester, "Add a secret");
    final concealed = tester.widget<TextField>(field("Value"));
    expect(concealed.obscureText, isTrue);
    expect(concealed.autofillHints, isNull);
    expect(concealed.enableSuggestions, isFalse);
    expect(
      inCloud(
        find.text(
          "The agent never sees the secret. lexe.bot makes the request and "
          "passes the answer to the agent.",
        ),
      ),
      findsOne,
    );
    expect(
      inCloud(
        find.text(
          "lexe.bot keeps the secret out of the chat and the copy of your "
          "chats. A program the agent writes could still print or send the "
          "secret.",
        ),
      ),
      findsOne,
    );
    expect(inCloud(find.text(pageLine)), findsOne);

    // A name with capitals and a space is refused by the name's field.
    await type(tester, "Name", "Mail Key");
    await type(tester, "Value", value);
    await tester.tap(inCloud(find.text("In requests to sites I name")));
    await tester.pumpAndSettle();
    await type(tester, "Sites, one per line", "api.mail.example");
    await press(tester, "Save");
    await drawUntil(
      tester,
      () =>
          tester.widget<TextField>(field("Name")).decoration?.errorText != null,
      what: "the name's refusal",
    );
    expect(
      tester.widget<TextField>(field("Value")).decoration?.errorText,
      isNull,
    );

    // Saved once the asleep home wakes.
    await type(tester, "Name", "mail-key");
    await press(tester, "Save");
    final put = sent.whereType<PutSecretIntent>().last;
    expect(put.name, "mail-key");
    expect(put.uses, [SecretUseView.request]);
    expect(put.sites, "api.mail.example");
    await untilShown(
      tester,
      inCloud(find.textContaining(RegExp(r"^Cloud is (asleep|waking)\."))),
    );
    expect(
      tester.widget<TextField>(field("Name")).controller?.text,
      "mail-key",
    );
    expect(tester.widget<TextField>(field("Value")).controller?.text, isEmpty);
    expect(held(tester), isNot(contains(value)));
    await drawUntil(
      tester,
      () =>
          listed(tester).contains("mail-key") &&
          home(store, "Cloud").secrets.change == null,
      what: "mail-key saved",
    );
    expect(listed(tester), [
      "deploy-key",
      "mail-key",
      "shop-password",
      "weather-key",
    ]);
    expect(field("Name"), findsNothing);

    // No widget holds the value: no text, and no field's controller.
    expect(find.textContaining(value), findsNothing);
    expect(held(tester), isNot(contains(value)));
  });

  testWidgets("the home's refusal shows over an empty value field, the name "
      "and sites kept", (tester) async {
    await pumpSettings(tester, scenario: "secrets_full");

    await press(tester, "Add a secret");
    await type(tester, "Name", "mail-key");
    await type(tester, "Value", value);
    await tester.tap(inCloud(find.text("In requests to sites I name")));
    await tester.pumpAndSettle();
    await type(tester, "Sites, one per line", "api.mail.example");
    await press(tester, "Save");
    await untilShown(
      tester,
      inCloud(
        find.text("Cloud keeps at most 50 secrets, so delete a secret first"),
      ),
    );

    String? text(String label) =>
        tester.widget<TextField>(field(label)).controller?.text;
    expect(text("Name"), "mail-key");
    expect(text("Sites, one per line"), "api.mail.example");
    expect(text("Value"), isEmpty);
    expect(
      tester.widget<TextField>(field("Value")).decoration?.helperText,
      "Type the value again.",
    );
    expect(find.textContaining(value), findsNothing);
    expect(held(tester), isNot(contains(value)));
  });

  testWidgets("a delete once asked", (tester) async {
    final (store: _, :sent) = await pumpSettings(tester);

    await press(tester, "Delete");
    expect(find.text("Delete deploy-key?"), findsOne);
    await tester.tap(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.ancestor(
          of: find.text("Delete"),
          matching: find.bySubtype<ButtonStyleButton>(),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(sent.whereType<DeleteSecretIntent>().map((intent) => intent.name), [
      "deploy-key",
    ]);
    await drawUntil(
      tester,
      () => listed(tester).length == 2,
      what: "deploy-key gone",
    );
    expect(listed(tester), ["shop-password", "weather-key"]);
  });

  testWidgets("the sites show for requests or pages, and say for a page that "
      "the site is the exact one", (tester) async {
    final (store: _, :sent) = await pumpSettings(tester);
    // The form's choice, not the list's line of the same words.
    Future<void> tick(String use) async {
      final choice = find.widgetWithText(CheckboxListTile, use);
      await tester.tap(inCloud(choice));
      await tester.pumpAndSettle();
    }

    const sites = "Sites, one per line";
    String? help() =>
        tester.widget<TextField>(field(sites)).decoration?.helperText;

    await press(tester, "Add a secret");
    expect(field(sites), findsNothing);
    await tick("In programs on the computer");
    expect(field(sites), findsNothing);
    await tick("In requests to sites I name");
    expect(field(sites), findsOne);
    expect(help(), isNull);
    await tick("In requests to sites I name");
    expect(field(sites), findsNothing);
    await tick("Typed into a page");
    expect(
      help(),
      "For a page, enter the page's exact site, such as accounts.example.com.",
    );

    await type(tester, "Name", "bank-password");
    await type(tester, "Value", value);
    await type(tester, sites, "login.bank.example");
    await press(tester, "Save");
    final put = sent.whereType<PutSecretIntent>().last;
    expect(put.name, "bank-password");
    expect(put.uses, [SecretUseView.program, SecretUseView.page]);
    expect(put.sites, "login.bank.example");
  });

  testWidgets("an edit shows once the home says it takes one; it opens "
      "filled in, without a name or a value, sends the uses and sites alone, "
      "and closes once done", (tester) async {
    final (:store, :sent) = await pumpSettings(tester);
    expect(button("Edit"), findsNothing);
    await wake(tester, store);
    expect(button("Edit"), findsNWidgets(3));
    expect(button("Delete"), findsNWidgets(3));

    await tester.tap(rowButton("weather-key", "Edit"));
    await tester.pumpAndSettle();
    expect(inCloud(find.text("Edit weather-key")), findsOne);
    expect(inCloud(find.text("The value stays as it is.")), findsOne);
    expect(field("Name"), findsNothing);
    expect(field("Value"), findsNothing);
    expect(ticked(tester), [true, false, false]);
    const sites = "Sites, one per line";
    expect(
      tester.widget<TextField>(field(sites)).controller?.text,
      "api.weather.example",
    );

    await tester.tap(
      inCloud(find.widgetWithText(CheckboxListTile, "Typed into a page")),
    );
    await tester.pumpAndSettle();
    await type(tester, sites, "api.weather.example\nwww.weather.example");
    await press(tester, "Save");
    final set = sent.whereType<SetSecretUsesIntent>().single;
    expect(set.name, "weather-key");
    expect(set.uses, [SecretUseView.request, SecretUseView.page]);
    expect(set.sites, "api.weather.example\nwww.weather.example");
    expect(sent.whereType<PutSecretIntent>(), isEmpty);
    const line =
        "In requests to api.weather.example and www.weather.example and "
        "pages on api.weather.example and www.weather.example";
    await untilShown(tester, inCloud(find.text(line)));
    await drawUntil(
      tester,
      () => home(store, "Cloud").secrets.change == null,
      what: "the edit dismissed",
    );
    expect(field(sites), findsNothing);
    expect(inCloud(find.text("Edit weather-key")), findsNothing);
  });

  testWidgets("an edit's bad site shows on its field, and the home's "
      "refusal of a secret since deleted over the buttons", (tester) async {
    final (:store, sent: _) = await pumpSettings(tester);
    await wake(tester, store);
    await tester.tap(rowButton("deploy-key", "Edit"));
    await tester.pumpAndSettle();
    await tester.tap(
      inCloud(
        find.widgetWithText(CheckboxListTile, "In requests to sites I name"),
      ),
    );
    await tester.pumpAndSettle();
    const sites = "Sites, one per line";
    await type(tester, sites, "api.deploy.example:443");
    await press(tester, "Save");
    await drawUntil(
      tester,
      () =>
          tester.widget<TextField>(field(sites)).decoration?.errorText != null,
      what: "the site's refusal",
    );

    await tester.tap(rowButton("deploy-key", "Delete"));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.ancestor(
          of: find.text("Delete"),
          matching: find.bySubtype<ButtonStyleButton>(),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await drawUntil(
      tester,
      () => !listed(tester).contains("deploy-key"),
      what: "deploy-key gone",
    );
    await type(tester, sites, "api.deploy.example");
    await press(tester, "Save");
    await untilShown(
      tester,
      inCloud(find.text("No secret is named deploy-key")),
    );
  });

  testWidgets("no Add while an edit is open, and an edit opens in place of "
      "the form that adds one", (tester) async {
    final (:store, :sent) = await pumpSettings(tester);
    await wake(tester, store);

    await tester.tap(rowButton("weather-key", "Edit"));
    await tester.pumpAndSettle();
    expect(button("Add a secret"), findsNothing);
    await press(tester, "Cancel");
    expect(inCloud(find.text("Edit weather-key")), findsNothing);
    expect(button("Add a secret"), findsOne);

    await press(tester, "Add a secret");
    expect(field("Name"), findsOne);
    expect(field("Value"), findsOne);
    expect(ticked(tester), [false, false, false]);
    expect(button("Add a secret"), findsNothing);

    await tester.tap(rowButton("deploy-key", "Edit"));
    await tester.pumpAndSettle();
    expect(inCloud(find.text("Edit deploy-key")), findsOne);
    expect(field("Name"), findsNothing);
    expect(ticked(tester), [false, true, false]);
    expect(button("Add a secret"), findsNothing);
    expect(sent.whereType<SetSecretUsesIntent>(), isEmpty);
  });

  testWidgets("on a phone, Edit and Delete go under a secret's words, at "
      "their start, and Delete alone stays beside them", (tester) async {
    final (:store, sent: _) = await pumpSettings(tester, width: 390);
    final name = inCloud(find.text("weather-key"));
    final uses = inCloud(find.text("In requests to api.weather.example"));
    final delete = rowButton("weather-key", "Delete");
    expect(
      tester.getTopLeft(delete).dy,
      lessThan(tester.getBottomLeft(uses).dy),
    );
    expect(
      tester.getTopLeft(delete).dx,
      greaterThan(tester.getTopRight(uses).dx),
    );

    await wake(tester, store);
    final edit = rowButton("weather-key", "Edit");
    expect(
      tester.getTopLeft(edit).dy,
      greaterThan(tester.getBottomLeft(uses).dy),
    );
    expect(tester.getTopLeft(edit).dx, tester.getTopLeft(name).dx);
    expect(tester.getTopLeft(delete).dy, tester.getTopLeft(edit).dy);
  });

  test("a typed secret's card names its site, never the secret, on the "
      "fake", () async {
    final store = startFake("secrets_kept");
    ChatSummary? signIn() => store.chats.value
        .where((chat) => chat.title == "Signing in to the shop")
        .firstOrNull;
    await until(() => signIn() != null);
    store.dispatch(OpenChatIntent(chat: signIn()!.id));
    ToolCallBlockContent? typed() =>
        [for (final key in store.blocks.keys) store.blocks[key].value.content]
            .whereType<ToolCallBlockContent>()
            .where((call) => call.name == "browser_type")
            .firstOrNull;
    await until(() => typed() != null);
    final title = typed()!.title;
    final expected = ("Typed a secret into", "accounts.shop.example");
    expect((title.action, title.detail), expected);
  });
}
