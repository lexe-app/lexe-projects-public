// The secrets a cloud home keeps, in Settings over the fake, with the cloud
// home asleep: the list and the machine home's line, a refusal by its
// field, a save that wakes the home and leaves no value in the widget tree
// from the moment the client has it, the sites for requests or pages, the
// home's refusal over an empty value, a delete once asked, and the card of
// a secret typed into a page.

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ChatSummary,
        DeleteSecretIntent,
        HomeView,
        Intent,
        OpenChatIntent,
        PutSecretIntent,
        SecretUseView,
        ToolCallBlockContent;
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
    "lexe.bot types it into a field for your agent, only on the sites you "
    "name. Your agent doesn't see it, but a command it runs could read it "
    "from the browser afterwards.";

/// Settings over the fake's `scenario`, tall enough to build all of it,
/// once the cloud home's secrets are read. Each intent sent is recorded in
/// `sent`.
Future<({ClientStore store, List<Intent> sent})> pumpSettings(
  WidgetTester tester, {
  String scenario = "secrets_kept",
}) async {
  const size = Size(800, 9600);
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final sent = <Intent>[];
  final store = await tester.runAsync(() async {
    final client = AppClient.fake(scenario: scenario, takesPayment: true);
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
        matching: find.text("Only lexe.bot's cloud home keeps secrets."),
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
          "The agent never sees it. lexe.bot makes the request and gives "
          "the agent the answer.",
        ),
      ),
      findsOne,
    );
    expect(
      inCloud(
        find.text(
          "Kept out of the chat and the log. A program the agent writes "
          "could still print it or send it.",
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
        find.text("This home keeps at most 50 secrets; delete one first"),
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
      "For a page, the exact site it is on, such as accounts.example.com.",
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
