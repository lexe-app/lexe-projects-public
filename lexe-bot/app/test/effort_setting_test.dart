// Settings' effort for new chats: under the model's, "Last used" until a
// level is fixed there, absent for a model that takes none, and waiting
// while the settings are read or take a change. On the fake: its scenarios,
// by name.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        FixNewChatEffortIntent,
        ModelsUpdate,
        SettingsUpdate,
        SettingsView,
        UnfixNewChatEffortIntent;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/composer.dart' show Composer;

import 'composer_test.dart' show settingsNaming, settle;
import 'effort_test.dart'
    show flash, kimi, model, models, pickEffort, qwen, shows;
import 'fake.dart' show drawUntil, startFake, until;
import 'fixtures.dart';
import 'settings_panes_test.dart' as panes show choose, pump;

const title = "Effort for new chats";
const modelTitle = "Model for new chats";

final Finder menu = find.byType(
  DropdownButton<({bool lastUsed, String? level})>,
);

/// The menu's loading circle, which it has while it waits.
final Finder circle = find.descendant(of: menu, matching: find.byType(Spinner));

/// The menu's arrow, which it has while it doesn't.
final Finder arrow = find.descendant(
  of: menu,
  matching: find.byIcon(Icons.arrow_drop_down),
);

/// Whether the menu waits: a loading circle is in its arrow's place.
bool waits() {
  final waits = circle.evaluate().isNotEmpty;
  expect(arrow.evaluate().isEmpty, waits);
  return waits;
}

/// Whether something over `element` hides it.
bool hidden(Element element) {
  var hidden = false;
  element.visitAncestorElements((ancestor) {
    hidden = switch (ancestor.widget) {
      Visibility(:final visible) => !visible,
      Opacity(:final opacity) => opacity == 0,
      _ => false,
    };
    return !hidden;
  });
  return hidden;
}

/// The names the closed menu shows: its choice's alone, or none. It holds
/// each row's name.
List<String> shown(WidgetTester tester) {
  final names = find.descendant(of: menu, matching: find.byType(Text));
  return [
    for (final name in names.evaluate())
      if (!hidden(name)) (name.widget as Text).data!,
  ];
}

/// Whether the menu is open: its rows are a route over the page's.
bool isOpen(WidgetTester tester) =>
    tester.state<NavigatorState>(find.byType(Navigator).first).canPop();

/// The open menu's rows, in order.
List<String> rows(WidgetTester tester) {
  final names = find.descendant(
    of: find.byType(DropdownMenuItem<({bool lastUsed, String? level})>),
    matching: find.byType(Text),
  );
  final rows = [
    for (final name in names.evaluate())
      (
        (name.renderObject! as RenderBox).localToGlobal(Offset.zero).dy,
        (name.widget as Text).data!,
      ),
  ]..sort((a, b) => a.$1.compareTo(b.$1));
  return [for (final (_, name) in rows) name];
}

/// Chooses `name` in the menu, once it can be opened.
Future<void> choose(WidgetTester tester, String name) async {
  expect(waits(), isFalse);
  await tester.tap(menu);
  await settle(tester);
  // The open menu's, over the closed one's.
  await tester.tap(find.text(name).last);
  await settle(tester);
}

/// Where the menu and what is in it are: its box, and its arrow's or loading
/// circle's.
(Rect, Rect) boxes(WidgetTester tester) {
  final mark = waits()
      ? find.ancestor(of: circle, matching: find.byType(SizedBox)).first
      : arrow;
  return (tester.getRect(menu), tester.getRect(mark));
}

/// The node that has the focus when the menu does.
FocusNode focusOf(WidgetTester tester) {
  final focus = find.descendant(of: menu, matching: find.byType(Focus));
  return tester.widget<Focus>(focus.first).focusNode!;
}

/// Settings over `store`, with the effort's menu in view, if it has one.
Future<void> showSettings(WidgetTester tester, ClientStore store) async {
  await tester.pumpWidget(
    AppearanceScope(
      appearance: Appearance(ThemeMode.system),
      child: MaterialApp(
        theme: LxTheme.light(),
        home: SettingsPage(store: store, onChat: (_) {}),
      ),
    ),
  );
  await settle(tester);
}

/// The settings page, tall enough to build all of it, with `settings` and
/// [models], over the store it gives.
Future<TestStore> pumpSettings(
  WidgetTester tester,
  SettingsView settings, {
  Size size = const Size(400, 3000),
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  t.apply(SettingsUpdate(settings: settings));
  t.apply(ModelsUpdate(models: models));
  await showSettings(tester, t.store);
  return t;
}

void main() {
  testWidgets("is under the model's, in line with it, Last used at first, "
      "and a screen reader calls it by its title", (tester) async {
    final semantics = tester.ensureSemantics();
    final t = await pumpSettings(tester, settingsNaming(flash.id));
    // A name as short as an effort's, which takes one line as it does.
    t.apply(ModelsUpdate(models: [model(flash.id, "Flash", flash.efforts)]));
    await tester.pump();
    expect(tester.takeException(), isNull);
    final above = tester.getRect(find.text(modelTitle));
    final label = tester.getRect(find.text(title));
    expect(label.top, greaterThan(above.bottom));
    expect(label.left, above.left);
    // Nothing between them but the model's menu.
    final modelMenu = tester.getRect(find.byType(DropdownButton<String>));
    expect(modelMenu.top, greaterThanOrEqualTo(above.bottom));
    expect(label.top, greaterThanOrEqualTo(modelMenu.bottom));
    expect(tester.getRect(menu).top, greaterThanOrEqualTo(label.bottom));
    expect(tester.getRect(menu).left, modelMenu.left);
    expect(tester.getRect(menu).size, modelMenu.size);

    expect(shown(tester), ["Last used"]);
    expect(
      tester.getSemantics(menu),
      isSemantics(
        label: "$title\nLast used",
        isButton: true,
        hasTapAction: true,
      ),
    );
    semantics.dispose();
  });

  testWidgets("lists Last used first, then Default and the levels of the "
      "model for new chats", (tester) async {
    final t = await pumpSettings(tester, settingsNaming(flash.id));
    for (final (model, levels) in [
      (flash, ["Low", "High", "Xhigh"]),
      (kimi, ["Low", "Max"]),
    ]) {
      t.apply(SettingsUpdate(settings: settingsNaming(model.id)));
      await tester.pump();
      await tester.tap(menu);
      await settle(tester);
      expect(rows(tester), ["Last used", "Default", ...levels]);
      await tester.tapAt(Offset.zero);
      await settle(tester);
      expect(isOpen(tester), isFalse);
    }
  });

  testWidgets("open at its first choice, leaves its title whole", (
    tester,
  ) async {
    await pumpSettings(tester, settingsNaming(flash.id));
    final over = tester.getRect(find.text(title));
    await tester.tap(menu);
    await settle(tester);
    // The open menu's box, which its list of rows fills.
    final rows = find.byType(
      DropdownMenuItem<({bool lastUsed, String? level})>,
    );
    final open = find.ancestor(of: rows.first, matching: find.byType(ListView));
    expect(tester.getRect(open).top, greaterThanOrEqualTo(over.bottom));
  });

  testWidgets("is absent where the model for new chats takes no effort", (
    tester,
  ) async {
    await pumpSettings(tester, settingsNaming(qwen.id));
    expect(find.text(modelTitle), findsOne);
    expect(find.text(title), findsNothing);
    expect(menu, findsNothing);
  });

  testWidgets("fixes the level chosen there, Default as none, and follows a "
      "new chat's pick again by Last used", (tester) async {
    final t = await pumpSettings(tester, settingsNaming(flash.id));
    await choose(tester, "High");
    await choose(tester, "Default");
    expect(t.dispatched, const [
      FixNewChatEffortIntent(effort: "high"),
      FixNewChatEffortIntent(),
    ]);

    t.dispatched.clear();
    final fixed = settingsNaming(flash.id, effort: "high", effortFixed: true);
    t.apply(SettingsUpdate(settings: fixed));
    await tester.pump();
    await choose(tester, "Last used");
    expect(t.dispatched, const [UnfixNewChatEffortIntent()]);
  });

  testWidgets("names the fixed level, Default for none or one that the model "
      "lacks, and Last used whatever was last used", (tester) async {
    final t = await pumpSettings(tester, settingsNaming(flash.id));
    for (final (effort, effortFixed, name) in [
      ("high", true, "High"),
      (null, true, "Default"),
      ("max", true, "Default"),
      ("high", false, "Last used"),
    ]) {
      final settings = settingsNaming(
        flash.id,
        effort: effort,
        effortFixed: effortFixed,
      );
      t.apply(SettingsUpdate(settings: settings));
      await tester.pump();
      expect(shown(tester), [name]);
    }
  });

  testWidgets("waits while a change of the settings is on its way: it names "
      "its choice beside a loading circle, no press or key opens it, and it "
      "keeps its box and the focus", (tester) async {
    final semantics = tester.ensureSemantics();
    SettingsView fixed({required bool pending}) => settingsNaming(
      flash.id,
      effort: "high",
      effortFixed: true,
      pending: pending,
    );
    final t = await pumpSettings(tester, fixed(pending: false));
    final rest = boxes(tester);
    focusOf(tester).requestFocus();
    await tester.pump();
    expect(focusOf(tester).hasPrimaryFocus, isTrue);

    t.apply(SettingsUpdate(settings: fixed(pending: true)));
    await tester.pump();
    expect(waits(), isTrue);
    expect(shown(tester), ["High"]);
    expect(boxes(tester), rest);
    expect(focusOf(tester).hasPrimaryFocus, isTrue);
    await tester.tap(menu, warnIfMissed: false);
    await settle(tester);
    expect(isOpen(tester), isFalse);
    for (final key in [LogicalKeyboardKey.enter, LogicalKeyboardKey.space]) {
      await tester.sendKeyEvent(key);
      await settle(tester);
      expect(isOpen(tester), isFalse);
    }
    // A screen reader hears the choice and that it waits, with nothing to
    // press.
    expect(
      tester.getSemantics(menu),
      isSemantics(
        label: "$title\nHigh\nLoading",
        isButton: true,
        hasTapAction: false,
      ),
    );
    expect(t.dispatched, isEmpty);

    // Written: the same key opens it again.
    t.apply(SettingsUpdate(settings: fixed(pending: false)));
    await tester.pump();
    expect(waits(), isFalse);
    expect(boxes(tester), rest);
    expect(focusOf(tester).hasPrimaryFocus, isTrue);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(isOpen(tester), isTrue);
    semantics.dispose();
  });

  testWidgets("a choice in a menu that was open as the wait began changes "
      "nothing", (tester) async {
    final t = await pumpSettings(tester, settingsNaming(flash.id));
    await tester.tap(menu);
    await settle(tester);
    expect(isOpen(tester), isTrue);

    t.apply(SettingsUpdate(settings: settingsNaming(flash.id, pending: true)));
    await tester.pump();
    await tester.tap(find.text("High").last);
    await settle(tester);
    expect(isOpen(tester), isFalse);
    expect(t.dispatched, isEmpty);
    expect(shown(tester), ["Last used"]);
  });

  testWidgets("names no choice until the settings are read, in the same box", (
    tester,
  ) async {
    final t = await pumpSettings(
      tester,
      settingsNaming(flash.id, effort: "high", loading: true),
    );
    expect(waits(), isTrue);
    expect(shown(tester), isEmpty);
    final loading = boxes(tester);
    await tester.tap(menu, warnIfMissed: false);
    await settle(tester);
    expect(isOpen(tester), isFalse);

    t.apply(SettingsUpdate(settings: settingsNaming(flash.id, effort: "high")));
    await tester.pump();
    expect(waits(), isFalse);
    expect(shown(tester), ["Last used"]);
    expect(boxes(tester), loading);
  });

  testWidgets("in a wide window, is a subsection of Agent, which the navbar "
      "lists under the model's", (tester) async {
    final t = await panes.pump(tester);
    t.apply(ModelsUpdate(models: models));
    t.apply(SettingsUpdate(settings: settingsNaming(flash.id)));
    await tester.pump();
    await panes.choose(tester, "Agent");
    // In the navbar and on its card.
    expect(find.text(title), findsNWidgets(2));
    final listed = tester.getRect(find.text(title).first);
    final above = tester.getRect(find.text(modelTitle).first);
    expect(listed.top, greaterThanOrEqualTo(above.bottom));
    expect(listed.left, above.left);
    expect(shown(tester), ["Last used"]);
    expect(
      tester.getRect(menu).size,
      tester.getRect(find.byType(DropdownButton<String>)).size,
    );

    await choose(tester, "Low");
    expect(t.dispatched.whereType<FixNewChatEffortIntent>(), const [
      FixNewChatEffortIntent(effort: "low"),
    ]);
  });

  group("on the fake,", () {
    /// What a scenario that answers late needs.
    const late = Duration(seconds: 30);

    /// A store over the fake in `scenario`, once it lists its models and
    /// has its settings, in a window tall enough to build all of Settings.
    Future<ClientStore> start(WidgetTester tester, String scenario) async {
      tester.view.physicalSize =
          const Size(800, 3000) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      // The fake starts outside the test's fake clock, which would hold its
      // replies.
      final store = await tester.runAsync(() async {
        final store = startFake(scenario);
        await until(
          () => store.models.value.isNotEmpty && store.settings.value != null,
        );
        return store;
      });
      return store!;
    }

    /// Draws until the menu names `name` and waits no more: only then can it
    /// be opened.
    Future<void> idleAt(WidgetTester tester, String name) => drawUntil(
      tester,
      () => circle.evaluate().isEmpty && shown(tester).join() == name,
      what: "the menu idle at $name",
      within: late,
    );

    /// A new chat's composer over `store`.
    Future<void> showNewChat(WidgetTester tester, ClientStore store) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: Composer(store: store, chat: null, run: null)),
        ),
      );
      await tester.pump();
    }

    testWidgets("in signed_in, is Last used at first, over Default and the "
        "model's levels", (tester) async {
      final store = await start(tester, "signed_in");
      await showSettings(tester, store);
      await idleAt(tester, "Last used");
      await tester.tap(menu);
      await settle(tester);
      expect(rows(tester), [
        "Last used",
        "Default",
        "None",
        "Low",
        "High",
        "Xhigh",
        "Max",
      ]);
    });

    testWidgets("in signed_in, a level chosen there is a new chat's, which a "
        "new chat's pick then leaves, until Last used is chosen", (
      tester,
    ) async {
      final store = await start(tester, "signed_in");
      await showSettings(tester, store);
      await idleAt(tester, "Last used");
      await choose(tester, "High");
      await idleAt(tester, "High");
      expect(store.settings.value!.effortFixed, isTrue);

      // A new chat starts on it, and its own pick leaves the setting.
      await showNewChat(tester, store);
      shows("High");
      await pickEffort(tester, "Low");
      shows("Low");
      await showSettings(tester, store);
      await idleAt(tester, "High");
      expect(store.settings.value!.effort, "high");

      await choose(tester, "Default");
      await idleAt(tester, "Default");
      expect(store.settings.value!.effort, isNull);
      expect(store.settings.value!.effortFixed, isTrue);

      // Last used: a new chat's pick is the setting again.
      await choose(tester, "Last used");
      await idleAt(tester, "Last used");
      expect(store.settings.value!.effortFixed, isFalse);
      await showNewChat(tester, store);
      await pickEffort(tester, "Xhigh");
      await drawUntil(
        tester,
        () =>
            store.settings.value!.effort == "xhigh" &&
            !store.settings.value!.pending,
      );
      await showSettings(tester, store);
      await idleAt(tester, "Last used");
    });

    testWidgets("in sync_connecting, names no choice, shut, until the "
        "settings are read", (tester) async {
      final store = await start(tester, "sync_connecting");
      await showSettings(tester, store);
      // The settings as this device last knew them aren't shown for the
      // log's.
      if (store.settings.value!.loading) {
        expect(waits(), isTrue);
        expect(shown(tester), isEmpty);
        await tester.tap(menu, warnIfMissed: false);
        await settle(tester);
        expect(isOpen(tester), isFalse);
      }
      await idleAt(tester, "Last used");
    });

    testWidgets("in sync_slow, waits, naming the choice, shut, while the "
        "settings take it", (tester) async {
      final store = await start(tester, "sync_slow");
      await showSettings(tester, store);
      await idleAt(tester, "Last used");
      await choose(tester, "High");
      await drawUntil(tester, () => store.settings.value!.pending);
      expect(waits(), isTrue);
      expect(shown(tester), ["High"]);
      await tester.tap(menu, warnIfMissed: false);
      await settle(tester);
      expect(isOpen(tester), isFalse);

      await idleAt(tester, "High");
      expect(store.settings.value!.effort, "high");
      expect(store.settings.value!.effortFixed, isTrue);
    });

    testWidgets("in model_quiet, the model for new chats has no effort to "
        "set", (tester) async {
      final store = await start(tester, "model_quiet");
      await showSettings(tester, store);
      expect(find.text(modelTitle), findsOne);
      expect(find.text(title), findsNothing);
    });

    testWidgets("in update_ready, is there whatever the homes set", (
      tester,
    ) async {
      final store = await start(tester, "update_ready");
      await showSettings(tester, store);
      await drawUntil(
        tester,
        () => store.homes.value.any((home) => home.lacksEffort),
        what: "a home from before efforts",
      );
      await idleAt(tester, "Last used");
    });
  });
}
