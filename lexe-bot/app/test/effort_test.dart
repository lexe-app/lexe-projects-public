// The composer's menu of reasoning efforts: its rows, what a pick sets for an
// open chat and for a new one, what a new chat's first message carries, when
// the menu waits, where it is absent, and its room in the bar. On the fake:
// its scenarios, by name.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AskedEffortView,
        ChatUpdate,
        ChatView,
        ErrorView,
        HomeKind,
        HomeView,
        HomesUpdate,
        Intent,
        ModelView,
        ModelsUpdate,
        PrivacyLevelView,
        RunView,
        SelectHomeIntent,
        SendIntent,
        SetEffortIntent,
        SetNewChatEffortIntent,
        SetSettingsIntent,
        SettingsUpdate,
        SettingsView;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme, Space;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/effort.dart' show EffortPicker;
import 'package:lexe_bot/widget/models.dart' show ModelPicker;
import 'package:lexe_bot/widget/pick_menu.dart'
    show PickCaption, PickRow, PickWaits;

import 'composer_test.dart'
    show pickModel, pumpComposer, settingsNaming, settle;
import 'fake.dart' show drawUntil, startFake, until, untilShown;
import 'fixtures.dart';
import 'free_models_test.dart' show free;
import 'phone_width_test.dart' show phone;

ModelView model(String id, String name, List<String> efforts) => ModelView(
  id: id,
  name: name,
  default_: id == "flash",
  seesImages: true,
  efforts: efforts,
  level: PrivacyLevelView.tee,
);

final flash = model("flash", "DeepSeek V4.1 Flash 1214", [
  "low",
  "high",
  "xhigh",
]);
final glm = model("glm", "GLM 5.3", flash.efforts);

/// Fewer levels, and one of its own.
final kimi = model("kimi", "Kimi K3.1 Pro", ["low", "max"]);
final qwen = model("qwen", "Qwen 3.5 Coder", []);
final models = [flash, glm, kimi, qwen];

/// Chat "a" on [flash], at `effort`, which this device asked its home to
/// change to `asked`, if given.
ChatView chatWith(String? effort, {String id = "a", AskedEffortView? asked}) =>
    ChatView(
      id: id,
      home: "cloud",
      title: "Notes",
      model: flash.id,
      effort: effort,
      askedEffort: asked,
      run: RunView.idle,
      modelQuiet: false,
      pending: false,
      held: true,
      browser: false,
    );

/// The cloud home, from before efforts if `lacksEffort`.
HomeView cloud({required bool lacksEffort}) {
  final home = homeAt(HomeKind.cloud, PrivacyLevelView.tee, selected: true);
  return HomeView(
    id: home.id,
    kind: home.kind,
    name: home.name,
    selected: home.selected,
    connections: home.connections,
    connectors: home.connectors,
    connect: home.connect,
    newChat: home.newChat,
    files: home.files,
    memory: home.memory,
    secrets: home.secrets,
    state: home.state,
    level: home.level,
    lacksEffort: lacksEffort,
  );
}

/// The composer with [models] listed, for a new chat, or for `chat`.
Future<TestStore> composer(
  WidgetTester tester, {
  ChatView? chat,
  SettingsView? settings,
}) async {
  final t = await pumpComposer(tester, chat: chat?.id);
  t.apply(ModelsUpdate(models: models));
  t.apply(SettingsUpdate(settings: settings));
  t.apply(ChatUpdate(chat: chat));
  await tester.pump();
  return t;
}

/// That the bar's menu names `effort`, or with none, that it names no
/// effort.
void shows(String? effort) => expect(
  find.byTooltip(
    effort == null ? "Reasoning effort" : "Reasoning effort: $effort",
  ),
  findsOne,
);

final Finder pill = find.descendant(
  of: find.byType(EffortPicker),
  matching: find.byType(TextButton),
);

/// The pill's loading circle, which it has while it waits.
final Finder circle = find.descendant(of: pill, matching: find.byType(Spinner));

/// The pill's chevron, which it has while it doesn't.
final Finder chevron = find.descendant(
  of: pill,
  matching: find.byIcon(LxIcons.chevronDown),
);

/// Whether the menu waits: a loading circle is in its chevron's place.
bool waits() {
  final waits = circle.evaluate().isNotEmpty;
  expect(chevron.evaluate().isEmpty, waits);
  return waits;
}

/// Presses the pill.
Future<void> openEfforts(WidgetTester tester) async {
  await tester.tap(find.byType(EffortPicker));
  await settle(tester);
}

/// That a press on the pill opens nothing.
Future<void> staysShut(WidgetTester tester) async {
  await openEfforts(tester);
  expect(find.byType(PickRow), findsNothing);
}

/// Where the pill and what is in it are: its box, its name's, and its
/// chevron's or loading circle's.
(Rect, Rect, Rect) boxes(WidgetTester tester) {
  final name = find.descendant(of: pill, matching: find.byType(Text));
  final mark = waits()
      ? find.ancestor(of: circle, matching: find.byType(SizedBox)).first
      : chevron;
  return (tester.getRect(pill), tester.getRect(name), tester.getRect(mark));
}

Future<void> pickEffort(WidgetTester tester, String name) async {
  await openEfforts(tester);
  await tester.tap(find.widgetWithText(PickRow, name));
  await settle(tester);
}

/// The open menu's rows by name, and those checked.
(List<String>, List<String>) rows(WidgetTester tester) {
  String name(PickRow row) => (row.child as Text).data!;
  final all = tester.widgetList<PickRow>(find.byType(PickRow));
  return (
    [for (final row in all) name(row)],
    [
      for (final row in all)
        if (row.checked) name(row),
    ],
  );
}

Future<void> sendHi(WidgetTester tester) async {
  await tester.enterText(find.byType(TextField), "Hi");
  await tester.pump();
  await tester.tap(find.byTooltip("Send"));
  await tester.pump();
}

List<T> sent<T extends Intent>(TestStore t) =>
    t.dispatched.whereType<T>().toList();

/// The picker of `efforts` alone, which `waits` as said, and what it picked.
/// Each call draws a picker of its own, unless they share a `key`.
Future<List<String?>> pumpPicker(
  WidgetTester tester,
  String? effort, {
  List<String> efforts = const ["none", "low", "high", "xhigh"],
  PickWaits? waits,
  Key? key,
}) async {
  final picked = <String?>[];
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: EffortPicker(
          key: key ?? UniqueKey(),
          efforts: efforts,
          effort: effort,
          waits: waits,
          onSelected: picked.add,
        ),
      ),
    ),
  );
  return picked;
}

void main() {
  testWidgets("lists Default, then the model's levels in order, capitalized", (
    tester,
  ) async {
    await pumpPicker(tester, null);
    await openEfforts(tester);
    final (names, _) = rows(tester);
    expect(names, ["Default", "None", "Low", "High", "Xhigh"]);
    // An empty name, which a provider's list could hold, shows as it is.
    expect(EffortPicker.nameOf(""), "");
    // Captioned as the model's menu is.
    final caption = tester.widget<PickCaption>(find.byType(PickCaption));
    expect(caption.text, "Reasoning effort");
  });

  testWidgets("names the picked level, and checks it", (tester) async {
    final semantics = tester.ensureSemantics();
    await pumpPicker(tester, "high");
    shows("High");
    expect(find.text("High"), findsOne);
    expect(find.bySemanticsLabel("Reasoning effort: High"), findsOne);
    await openEfforts(tester);
    expect(rows(tester).$2, ["High"]);
    semantics.dispose();
  });

  testWidgets("is Default with none picked, or one the model lacks", (
    tester,
  ) async {
    for (final effort in [null, "max"]) {
      await pumpPicker(tester, effort);
      shows("Default");
      await openEfforts(tester);
      expect(rows(tester).$2, ["Default"]);
    }
  });

  testWidgets("is absent for a model with no levels", (tester) async {
    await pumpPicker(tester, "high", efforts: const []);
    expect(find.byType(TextButton), findsNothing);
    expect(tester.getSize(find.byType(EffortPicker)), Size.zero);
  });

  testWidgets("picks a level and closes, and Default as none", (tester) async {
    final picked = await pumpPicker(tester, "high");
    await pickEffort(tester, "Low");
    expect(picked, ["low"]);
    expect(find.byType(PickRow), findsNothing);
    await pickEffort(tester, "Default");
    expect(picked, ["low", null]);
  });

  testWidgets("can't be opened while a pick is on its way: it names the pick "
      "beside a loading circle, busy and not disabled, in the same box", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await pumpPicker(tester, "high");
    final rest = boxes(tester);
    expect(waits(), isFalse);

    await pumpPicker(tester, "high", waits: PickWaits.named);
    expect(waits(), isTrue);
    shows("High");
    expect(boxes(tester), rest);
    await staysShut(tester);
    // A screen reader hears the name and that it waits, on a button that it
    // can still reach.
    expect(
      tester.getSemantics(pill),
      isSemantics(
        label: "Reasoning effort: High\nLoading",
        isButton: true,
        hasEnabledState: true,
        isEnabled: true,
        isFocusable: true,
      ),
    );
    semantics.dispose();
  });

  testWidgets("names none until the effort is known, in the same box", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await pumpPicker(tester, "high");
    final rest = boxes(tester);

    await pumpPicker(tester, "high", waits: PickWaits.unnamed);
    expect(waits(), isTrue);
    shows(null);
    expect(find.byTooltip("Reasoning effort: High"), findsNothing);
    // The name is unseen, and keeps its room.
    final name = find.descendant(of: pill, matching: find.text("High"));
    final seen = find.ancestor(of: name, matching: find.byType(Opacity));
    expect(tester.widget<Opacity>(seen.first).opacity, 0);
    expect(boxes(tester), rest);
    await staysShut(tester);
    expect(
      tester.getSemantics(pill),
      isSemantics(
        label: "Reasoning effort\nLoading",
        isButton: true,
        isEnabled: true,
      ),
    );
    semantics.dispose();
  });

  testWidgets("closes once it waits", (tester) async {
    const key = ValueKey("picker");
    await pumpPicker(tester, "high", key: key);
    await openEfforts(tester);
    expect(find.byType(PickRow), findsWidgets);
    await pumpPicker(tester, "high", key: key, waits: PickWaits.named);
    await settle(tester);
    expect(find.byType(PickRow), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets("sets an effort for an open chat alone, Default as none", (
    tester,
  ) async {
    final t = await composer(
      tester,
      chat: chatWith("low"),
      settings: settingsNaming(null),
    );
    shows("Low");
    await pickEffort(tester, "High");
    // It changes once the chat does.
    shows("Low");
    await pickEffort(tester, "Default");
    expect(t.dispatched, const [
      SetEffortIntent(chat: "a", effort: "high"),
      SetEffortIntent(chat: "a"),
    ]);
    t.apply(ChatUpdate(chat: chatWith("high")));
    await tester.pump();
    shows("High");
  });

  testWidgets("sets an effort for a new chat and the settings, whose model is "
      "fixed", (tester) async {
    final t = await composer(
      tester,
      settings: settingsNaming(flash.id, fixed: true),
    );
    await pickEffort(tester, "High");
    expect(t.dispatched, const [SetNewChatEffortIntent(effort: "high")]);
    // It shows at once, before the settings come back.
    shows("High");
    await sendHi(tester);
    expect(sent<SendIntent>(t), const [
      SendIntent(text: "Hi", effort: "high", namesEffort: true),
    ]);
    expect(t.store.newChatEffort.value, isNull);
  });

  testWidgets("clears the settings' effort by Default, and sends none", (
    tester,
  ) async {
    final t = await composer(
      tester,
      settings: settingsNaming(flash.id, effort: "high"),
    );
    shows("High");
    await pickEffort(tester, "Default");
    expect(t.dispatched, const [SetNewChatEffortIntent()]);
    shows("Default");
    await sendHi(tester);
    // None, which it names: the model's default.
    expect(sent<SendIntent>(t), const [
      SendIntent(text: "Hi", namesEffort: true),
    ]);
  });

  testWidgets("leaves it to the core whether a pick changes the settings", (
    tester,
  ) async {
    final t = await composer(
      tester,
      settings: settingsNaming(flash.id, effort: "high"),
    );
    await pickEffort(tester, "High");
    expect(t.dispatched, const [SetNewChatEffortIntent(effort: "high")]);
  });

  testWidgets("is a new chat's alone while the settings fix their effort", (
    tester,
  ) async {
    final t = await composer(
      tester,
      settings: settingsNaming(flash.id, effort: "high", effortFixed: true),
    );
    shows("High");
    await pickEffort(tester, "Low");
    // The core keeps the settings as they are.
    expect(t.dispatched, const [SetNewChatEffortIntent(effort: "low")]);
    shows("Low");
    await sendHi(tester);
    expect(sent<SendIntent>(t), const [
      SendIntent(text: "Hi", effort: "low", namesEffort: true),
    ]);
  });

  testWidgets("starts a new chat on the settings' effort, with none picked", (
    tester,
  ) async {
    final t = await composer(
      tester,
      settings: settingsNaming(flash.id, effort: "high"),
    );
    shows("High");
    await sendHi(tester);
    expect(sent<SendIntent>(t), const [
      SendIntent(text: "Hi", effort: "high", namesEffort: true),
    ]);
  });

  testWidgets("starts a new chat on no effort where the model lacks the "
      "settings'", (tester) async {
    final t = await composer(
      tester,
      settings: settingsNaming(kimi.id, effort: "high"),
    );
    shows("Default");
    await sendHi(tester);
    expect(sent<SendIntent>(t), const [
      SendIntent(text: "Hi", namesEffort: true),
    ]);
  });

  testWidgets("names no effort, and can't be opened, until the settings are "
      "read", (tester) async {
    for (final unread in [
      null,
      settingsNaming(flash.id, effort: "high", loading: true),
    ]) {
      final t = await composer(tester, settings: unread);
      shows(null);
      expect(waits(), isTrue);
      await staysShut(tester);
      // A message sent meanwhile names none: its home goes by the settings.
      await sendHi(tester);
      expect(sent<SendIntent>(t), const [SendIntent(text: "Hi")]);

      t.apply(
        SettingsUpdate(settings: settingsNaming(flash.id, effort: "low")),
      );
      await tester.pump();
      shows("Low");
      expect(waits(), isFalse);
      await openEfforts(tester);
      expect(rows(tester).$2, ["Low"]);
    }
  });

  testWidgets("waits, naming the pick, while a change of the settings is on "
      "its way", (tester) async {
    final t = await composer(tester, settings: settingsNaming(flash.id));
    await pickEffort(tester, "High");
    // The core's answer: the change is kept, and on its way.
    void read({required bool pending}) => t.apply(
      SettingsUpdate(
        settings: settingsNaming(flash.id, effort: "high", pending: pending),
      ),
    );
    read(pending: true);
    await tester.pump();
    shows("High");
    expect(waits(), isTrue);
    await staysShut(tester);
    // It starts a chat meanwhile as it will once written.
    await sendHi(tester);
    expect(sent<SendIntent>(t), const [
      SendIntent(text: "Hi", effort: "high", namesEffort: true),
    ]);

    read(pending: false);
    await tester.pump();
    shows("High");
    expect(waits(), isFalse);
    await openEfforts(tester);
    expect(rows(tester).$2, ["High"]);
  });

  testWidgets("waits in an open chat, naming the effort asked for, and not "
      "on a change of the settings", (tester) async {
    final t = await composer(
      tester,
      chat: chatWith("low"),
      settings: settingsNaming(flash.id, pending: true),
    );
    shows("Low");
    expect(waits(), isFalse);

    // Asked for High, then for the default.
    for (final (asked, name) in [("high", "High"), (null, "Default")]) {
      final view = chatWith("low", asked: AskedEffortView(effort: asked));
      t.apply(ChatUpdate(chat: view));
      await tester.pump();
      shows(name);
      expect(waits(), isTrue);
      await staysShut(tester);
    }
    expect(t.dispatched, isEmpty);

    // Refused: the chat's own again.
    t.apply(ChatUpdate(chat: chatWith("low")));
    await tester.pump();
    shows("Low");
    expect(waits(), isFalse);
  });

  testWidgets("keeps its box, and the bar its places, loading, read, waiting "
      "and written", (tester) async {
    SettingsView settings({bool loading = false, bool pending = false}) =>
        settingsNaming(
          flash.id,
          effort: "high",
          loading: loading,
          pending: pending,
        );
    final t = await composer(tester, settings: settings(loading: true));
    List<Rect> places() => [
      for (final finder in [
        find.byType(ModelPicker),
        find.byType(EffortPicker),
        find.byTooltip("Send"),
      ])
        tester.getRect(finder),
      boxes(tester).$1,
      boxes(tester).$2,
      boxes(tester).$3,
    ];
    final loading = places();
    expect(waits(), isTrue);
    for (final (now, waiting) in [
      (settings(), false),
      (settings(pending: true), true),
      (settings(), false),
    ]) {
      t.apply(SettingsUpdate(settings: now));
      await tester.pump();
      expect(waits(), waiting);
      expect(places(), loading);
    }
  });

  testWidgets("shows Default on a model that lacks the effort, until one takes "
      "it", (tester) async {
    await composer(tester, settings: settingsNaming(flash.id));
    await pickEffort(tester, "High");
    await pickModel(tester, kimi.name);
    shows("Default");
    await pickModel(tester, glm.name);
    shows("High");
  });

  testWidgets("offers no effort on a model that takes none", (tester) async {
    await composer(tester, settings: settingsNaming(qwen.id));
    expect(find.byTooltip("Model: ${qwen.name}"), findsOne);
    expect(find.textContaining("Default"), findsNothing);
    expect(tester.getSize(find.byType(EffortPicker)).width, 0);
  });

  testWidgets("offers no effort on a home that sets none, for a new chat and "
      "an open one", (tester) async {
    for (final chat in [null, chatWith("high")]) {
      final t = await composer(
        tester,
        chat: chat,
        settings: settingsNaming(flash.id, effort: "high"),
      );
      t.apply(HomesUpdate(homes: [cloud(lacksEffort: false)]));
      await tester.pump();
      shows("High");
      t.apply(HomesUpdate(homes: [cloud(lacksEffort: true)]));
      await tester.pump();
      expect(find.byTooltip("Model: ${flash.name}"), findsOne);
      expect(find.byTooltip("Reasoning effort: High"), findsNothing);
    }
  });

  testWidgets("a pick that comes after another chat opened sets nothing", (
    tester,
  ) async {
    final t = await composer(tester, chat: chatWith("low"));
    final pick = tester
        .widget<EffortPicker>(find.byType(EffortPicker))
        .onSelected;
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: Composer(store: t.store, chat: "b", run: null),
        ),
      ),
    );
    pick("high");
    expect(t.dispatched, isEmpty);
  });

  testWidgets("opening another chat forgets a new chat's pick, which the "
      "settings hold", (tester) async {
    final t = TestStore()..signIn();
    void read(String? effort) => t.apply(
      SettingsUpdate(settings: settingsNaming(flash.id, effort: effort)),
    );
    t.apply(ModelsUpdate(models: models));
    read("low");
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: t.store)),
      ),
    );
    await pickEffort(tester, "Default");
    expect(sent<SetNewChatEffortIntent>(t), const [SetNewChatEffortIntent()]);
    read(null);
    t.apply(ChatUpdate(chat: chatWith("low")));
    await settle(tester);
    shows("Low");
    // Another device picks High for new chats meanwhile.
    read("high");
    t.apply(const ChatUpdate());
    await settle(tester);
    shows("High");
    await sendHi(tester);
    expect(sent<SendIntent>(t), const [
      SendIntent(text: "Hi", effort: "high", namesEffort: true),
    ]);
  });

  testWidgets("so does going back to a phone's list of chats", (tester) async {
    final t = await composer(tester, settings: settingsNaming(flash.id));
    await pickEffort(tester, "High");
    t.store.newChatModel.value = glm.id;
    t.store.openChat(null);
    await tester.pump();
    shows("Default");
    // The model's pick stays.
    expect(t.store.newChatPicks, (
      model: glm.id,
      effort: null,
      namesEffort: true,
    ));
  });

  testWidgets("starts a new chat on no effort where the model picked lacks "
      "the effort picked", (tester) async {
    final t = await composer(tester, settings: settingsNaming(flash.id));
    await pickEffort(tester, "High");
    await pickModel(tester, kimi.name);
    shows("Default");
    await sendHi(tester);
    expect(sent<SendIntent>(t), [
      SendIntent(text: "Hi", model: kimi.id, namesEffort: true),
    ]);
  });

  testWidgets("a Free account's pick is written for new chats too", (
    tester,
  ) async {
    final t = await composer(tester, settings: settingsNaming(flash.id));
    t.store.credits.value = free;
    await tester.pump();
    await pickEffort(tester, "High");
    expect(t.dispatched, const [SetNewChatEffortIntent(effort: "high")]);
    expect(sent<SetSettingsIntent>(t), isEmpty);
    shows("High");
  });

  testWidgets(
    "on a desktop, a pick puts the focus back in the field",
    (tester) async {
      await composer(tester, settings: settingsNaming(flash.id));
      final field = tester.widget<TextField>(find.byType(TextField)).focusNode!;
      expect(field.hasFocus, isFalse);
      await pickEffort(tester, "Low");
      expect(field.hasFocus, isTrue);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  for (final (width, scale, model, stacked) in [
    (390.0, 1.0, glm, false),
    (320.0, 1.0, flash, true),
    (320.0, 3.0, flash, true),
  ]) {
    testWidgets(
      "fits both pickers, Send and the menu at $width wide and $scale text",
      (tester) async {
        await phone(tester, size: Size(width, 844));
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final t = TestStore()..signIn();
        t.apply(ModelsUpdate(models: models));
        t.apply(SettingsUpdate(settings: settingsNaming(model.id)));
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: Scaffold(
              body: Padding(
                padding: const EdgeInsets.all(Space.s300),
                child: Column(
                  children: [
                    const Spacer(),
                    Composer(store: t.store, chat: null, run: null),
                  ],
                ),
              ),
            ),
          ),
        );
        await tester.pump();
        expect(tester.takeException(), isNull);
        final [modelAt, effortAt, sendAt] = [
          for (final finder in [
            find.byType(ModelPicker),
            find.byType(EffortPicker),
            find.byTooltip("Send"),
          ])
            tester.getRect(finder),
        ];
        if (stacked) {
          expect(effortAt.top, greaterThanOrEqualTo(modelAt.bottom));
          expect(effortAt.left, modelAt.left);
        } else {
          expect(effortAt.left, greaterThanOrEqualTo(modelAt.right));
        }
        expect(effortAt.right, lessThanOrEqualTo(sendAt.left));
        expect(sendAt.right, lessThan(width));
        if (scale == 1) {
          final text = tester.renderObject<RenderBox>(find.text("Default"));
          expect(
            text.size.width,
            greaterThanOrEqualTo(text.getMaxIntrinsicWidth(double.infinity)),
          );
        }

        await openEfforts(tester);
        expect(tester.takeException(), isNull);
        final menu = tester.getRect(
          find
              .ancestor(
                of: find.byType(PickCaption),
                matching: find.byType(Material),
              )
              .first,
        );
        expect(menu.left, greaterThanOrEqualTo(Space.s200));
        expect(menu.right, lessThanOrEqualTo(width - Space.s200));
        expect(menu.bottom, lessThanOrEqualTo(effortAt.top));
      },
    );
  }

  group("on the fake,", () {
    /// What a scenario that answers late needs.
    const late = Duration(seconds: 30);

    /// A new chat's pane over the fake in `scenario`, once it lists its
    /// models and has its settings.
    Future<ClientStore> start(
      WidgetTester tester, [
      String scenario = "signed_in",
    ]) async {
      // The fake starts outside the test's fake clock, which would hold its
      // replies.
      final store = await tester.runAsync(() async {
        final store = startFake(scenario);
        await until(
          () => store.models.value.isNotEmpty && store.settings.value != null,
        );
        return store;
      });
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: ChatPane(store: store!)),
        ),
      );
      await tester.pump();
      return store;
    }

    /// Draws until the pill names `effort` and waits no more: only then can
    /// its menu be opened.
    Future<void> idleAt(WidgetTester tester, String effort) => drawUntil(
      tester,
      () =>
          find.byTooltip("Reasoning effort: $effort").evaluate().isNotEmpty &&
          circle.evaluate().isEmpty,
      what: "the pill idle at $effort",
      within: late,
    );

    /// Draws until the settings hold `effort` with no change on its way.
    /// The pill names a new chat's pick before they do.
    Future<void> written(
      WidgetTester tester,
      ClientStore store,
      String? effort,
    ) => drawUntil(
      tester,
      () =>
          store.settings.value!.effort == effort &&
          !store.settings.value!.pending,
      what: "the settings at $effort",
      within: late,
    );

    /// Opens the fake's chat titled `title`, and draws until it shows.
    Future<void> open(
      WidgetTester tester,
      ClientStore store,
      String title,
    ) async {
      String? id() => store.chats.value
          .where((chat) => chat.title == title)
          .firstOrNull
          ?.id;
      await drawUntil(tester, () => id() != null, what: "the chat $title");
      store.openChat(id());
      await drawUntil(
        tester,
        () => store.chat.value?.id == id(),
        what: "the chat $title, open",
      );
    }

    testWidgets("a pick is then the settings', and the next new chat's", (
      tester,
    ) async {
      final store = await start(tester);
      await idleAt(tester, "Default");
      await pickEffort(tester, "High");
      await written(tester, store, "high");
      await idleAt(tester, "High");
      await sendHi(tester);
      await drawUntil(tester, () => store.chat.value?.effort == "high");
      store.openChat(null);
      await drawUntil(tester, () => store.chat.value == null);
      await idleAt(tester, "High");
      await pickEffort(tester, "Default");
      await written(tester, store, null);
      await idleAt(tester, "Default");
    });

    testWidgets("an open chat's pick is its alone", (tester) async {
      final store = await start(tester);
      await sendHi(tester);
      await drawUntil(tester, () => store.chat.value?.held ?? false);
      await idleAt(tester, "Default");
      await pickEffort(tester, "High");
      await idleAt(tester, "High");
      expect(store.chat.value?.effort, "high");
      expect(store.settings.value?.effort, isNull);
    });

    testWidgets("in sync_connecting, names none, its menu shut, until the "
        "settings are read", (tester) async {
      final store = await start(tester, "sync_connecting");
      // The settings as this device last knew them aren't shown for the
      // log's.
      if (store.settings.value!.loading) {
        shows(null);
        expect(waits(), isTrue);
        await staysShut(tester);
      }
      await idleAt(tester, "High");
      expect(store.settings.value!.loading, isFalse);
    });

    testWidgets("in sync_slow, waits, named, its menu shut, while the "
        "settings take a new chat's pick", (tester) async {
      final store = await start(tester, "sync_slow");
      await idleAt(tester, "Default");
      await pickEffort(tester, "High");
      await drawUntil(tester, () => store.settings.value!.pending);
      shows("High");
      expect(waits(), isTrue);
      await staysShut(tester);

      await idleAt(tester, "High");
      expect(store.settings.value!.effort, "high");
      expect(store.settings.value!.pending, isFalse);
    });

    testWidgets("in sync_slow, waits in an open chat until its home has set "
        "the effort", (tester) async {
      final store = await start(tester, "sync_slow");
      await open(tester, store, "Three days in Lisbon");
      await idleAt(tester, "Default");
      await pickEffort(tester, "High");
      await drawUntil(tester, () => store.chat.value?.askedEffort != null);
      shows("High");
      expect(waits(), isTrue);
      await staysShut(tester);

      await idleAt(tester, "High");
      expect(store.chat.value?.effort, "high");
    });

    testWidgets("in effort_fixed, starts a chat on no effort by Default, "
        "though the settings fix one", (tester) async {
      final store = await start(tester, "effort_fixed");
      await idleAt(tester, "High");
      await pickEffort(tester, "Default");
      await idleAt(tester, "Default");
      await sendHi(tester);
      // Its home takes the send at its word, the settings' effort aside.
      await drawUntil(
        tester,
        () => store.chat.value?.held ?? false,
        within: late,
      );
      expect(store.chat.value!.effort, isNull);
      await idleAt(tester, "Default");
      expect(store.settings.value!.effort, "high");
      expect(store.settings.value!.effortFixed, isTrue);
    });

    testWidgets("in effort_refused, waits in an open chat, and is the chat's "
        "own again once refused", (tester) async {
      final store = await start(tester, "effort_refused");
      final refusals = <ErrorView>[];
      final listening = store.errors.listen(refusals.add);
      addTearDown(listening.cancel);
      await open(tester, store, "Three days in Lisbon");
      await idleAt(tester, "Default");
      await pickEffort(tester, "High");
      // It names the effort asked for until the home answers.
      await drawUntil(tester, () => store.chat.value?.askedEffort != null);
      shows("High");
      expect(waits(), isTrue);
      await staysShut(tester);

      await idleAt(tester, "Default");
      expect(store.chat.value?.effort, isNull);
      expect(refusals.single.message, endsWith("take that effort."));
    });

    testWidgets("in sync_offline, a pick waits, named, for as long as "
        "nothing reaches the server", (tester) async {
      final store = await start(tester, "sync_offline");
      await idleAt(tester, "Default");
      await pickEffort(tester, "High");
      await drawUntil(tester, () => store.settings.value!.pending);
      shows("High");
      expect(waits(), isTrue);
      await staysShut(tester);
    });

    testWidgets("in model_quiet, the model has no menu for an effort", (
      tester,
    ) async {
      await start(tester, "model_quiet");
      await untilShown(tester, find.byTooltip("Model: Qwen 3.5 Coder"));
      expect(pill, findsNothing);
      expect(tester.getSize(find.byType(EffortPicker)).width, 0);
    });

    testWidgets("in update_ready, a home from before efforts has no menu, "
        "for a new chat or an open one", (tester) async {
      final store = await start(tester, "update_ready");
      await idleAt(tester, "Default");
      final laptop = store.homes.value.firstWhere(
        (home) => home.name == "Work laptop",
      );
      expect(laptop.lacksEffort, isTrue);
      store.dispatch(SelectHomeIntent(home: laptop.id));
      await drawUntil(tester, () => store.selectedHome?.id == laptop.id);
      expect(pill, findsNothing);

      await open(tester, store, "Weekly report");
      expect(store.chat.value!.home, laptop.id);
      expect(find.byType(ModelPicker), findsOne);
      expect(pill, findsNothing);
    });
  });
}
