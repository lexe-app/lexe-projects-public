// The whole flow on the fake, on a device: sign up with an email and the
// code mailed to it, save the recovery code, agree to where what you send
// goes, send, watch a streamed reply
// with a tool call, approve, stop a long one, rewind, edit, regenerate,
// fork, change the password, lock and unlock, then sign in to the fake's
// seeded account, pair its machine home and look through its chats. It
// screenshots each screen, in light and in dark.
//
// `just flow <platform>` runs it and copies the screenshots out.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AssistantBlockContent,
        BlockContent,
        HomeKind,
        PendingSendBlockContent,
        RunView,
        UserBlockContent,
        WakingHomeState,
        WorkingSessionView;
import 'package:flutter/gestures.dart'
    show PointerDeviceKind, kSecondaryMouseButton;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/blocks.dart'
    show EditMessage, HoverActions, StreamingDot;
import 'package:lexe_bot/widget/chats.dart' show CreditsLabel;
import 'package:lexe_bot/widget/components.dart'
    show WordedField, asksModelConsent, isDesktop;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/homes.dart' show HomeTile;
import 'package:lexe_bot/widget/menu.dart' show MoreMenu;

import 'harness.dart';

const String password = "a long and unusual passphrase";
const String newPassword = "another rather unusual passphrase";

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  logger.init();

  for (final themeMode in themeModes) {
    Future<Tour> start(WidgetTester tester) async {
      // A desktop window, at a size every run shares.
      sizeWindow(tester);
      final fake = FakeClient(scenario: "signed_out");
      final h = Harness.fake(tester, themeMode: themeMode, fake: fake);
      await h.start();
      return Tour(h);
    }

    const timeout = Timeout(Duration(minutes: 10));
    testWidgets("a new account, ${themeMode.name}", (tester) async {
      await (await start(tester)).newAccount();
    }, timeout: timeout);
    // A fresh fake: signing in to it opens its seeded account.
    testWidgets("the seeded account, ${themeMode.name}", (tester) async {
      await (await start(tester)).seededAccount();
    }, timeout: timeout);
  }
}

class Tour {
  Tour(this.h);

  final Harness h;

  WidgetTester get tester => this.h.tester;

  Finder get composerField => find.descendant(
    of: find.byType(Composer),
    matching: find.byType(TextField),
  );

  Finder button(String tooltipPrefix) => find.byWidgetPredicate(
    (widget) =>
        widget is IconButton &&
        (widget.tooltip?.startsWith(tooltipPrefix) ?? false),
  );

  Finder text(String text) => find.textContaining(text, findRichText: true);

  /// The text field labelled `label`, in the field or above it: a
  /// [WordedField] stands a label too wide for its field above it.
  Finder field(String label) {
    final holding = find.widgetWithText(TextField, label);
    return find.byElementPredicate(
      (element) =>
          element.widget is TextField &&
          (element.findAncestorWidgetOfExactType<WordedField>()?.label ==
                  label ||
              holding.evaluate().contains(element)),
      description: 'the text field labelled "$label"',
    );
  }

  /// `finder`, among the chat's blocks only.
  Finder inChat(Finder finder) =>
      find.descendant(of: find.byType(BlockListView), matching: finder);

  /// A text field that shows an error, within `of` if given.
  Finder fieldError({Finder? of}) {
    final error = find.byWidgetPredicate(
      (widget) =>
          widget is InputDecorator && widget.decoration.errorText != null,
    );
    return of == null ? error : find.descendant(of: of, matching: error);
  }

  /// Whether a block of the open chat is as `test` says.
  bool anyBlock(bool Function(BlockContent content) test) {
    final blocks = this.h.store.blocks;
    return blocks.keys.any((key) => test(blocks[key].value.content));
  }

  /// Whether the open chat holds `message`, sent or on its way.
  bool holds(String message) => this.anyBlock(
    (content) => switch (content) {
      UserBlockContent(:final text) ||
      PendingSendBlockContent(:final text) => text.contains(message),
      _ => false,
    },
  );

  /// Whether the open chat's reply is still being written.
  bool get replying => this.anyBlock(
    (content) => content is AssistantBlockContent && content.streaming,
  );

  /// Whether the client works on signing up, in or out, or on unlocking.
  bool get working => this.h.store.session.value is WorkingSessionView;

  /// Scrolls the chat to its first block.
  Future<void> scrollToTop() async {
    final list = find
        .descendant(
          of: find.byType(BlockListView),
          matching: find.byType(Scrollable),
        )
        .first;
    for (var i = 0; i < 10; i++) {
      await this.tester.drag(list, const Offset(0, 1000));
      await this.h.settle(const Duration(milliseconds: 100));
    }
  }

  /// Types `text` into `field`, which it taps first unless it has focus: a
  /// field that lost focus takes no text until focused again.
  Future<void> type(Finder field, String text) async {
    // A phone's keyboard may cover the field, below the one just typed in,
    // so scroll down to it as a person would.
    if (this.tester.view.viewInsets.bottom > 0) await this.scrollFormTo(field);
    await this.h.until(field);
    final editable = this.tester.widget<EditableText>(
      find.descendant(of: field, matching: find.byType(EditableText)),
    );
    if (!editable.focusNode.hasFocus) {
      // Centred, clear of a header above it and a keyboard below.
      await Scrollable.ensureVisible(
        this.tester.element(field.first),
        alignment: 0.5,
      );
      await this.h.settle(const Duration(milliseconds: 200));
      await this.h.tap(field);
    }
    await this.tester.enterText(field, text);
    await this.h.settle(const Duration(milliseconds: 200));
  }

  /// Scrolls a form down until `finder` is built.
  Future<void> scrollFormTo(Finder finder) async {
    if (finder.evaluate().isNotEmpty) return;
    await this.tester.scrollUntilVisible(
      finder,
      100,
      scrollable: find.byType(Scrollable).first,
    );
  }

  /// Agrees on the step before the account's first use on this device, where
  /// the platform asks it, shooting it as `shot` if given.
  Future<void> agree({String? shot}) async {
    if (!asksModelConsent) return;
    await this.h.until(find.text("Before you start"));
    if (shot != null) await this.h.shoot(shot);
    await this.press(find.text("Agree and continue"));
  }

  /// Taps a form's button, which may be under the keyboard or below the
  /// fields.
  Future<void> press(Finder button) async {
    await this.hideKeyboard();
    await this.scrollFormTo(button);
    await Scrollable.ensureVisible(
      this.tester.element(button.first),
      alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
    );
    await this.h.settle(const Duration(milliseconds: 200));
    await this.h.tap(button);
  }

  /// Hides a phone's keyboard, which covers what is under it.
  Future<void> hideKeyboard() async {
    if (isDesktop) return;
    FocusManager.instance.primaryFocus?.unfocus();
    await this.h.settle(const Duration(milliseconds: 600));
    await this.h.untilThat(
      "the keyboard to close",
      () => this.tester.view.viewInsets.bottom == 0,
    );
  }

  /// Sends `message`, once the composer holds it, and waits for the chat to
  /// hold it. It may not show, as the reply can push it out of view.
  Future<void> send(String message) async {
    await this.type(this.composerField, message);
    await this.h.until(
      find.descendant(of: find.byType(Composer), matching: find.text(message)),
    );
    await this.h.tap(this.button("Send"));
    final chat = find.byType(BlockListView);
    await this.h.until(chat);
    // The smallest phone's keyboard leaves the chat no room.
    if (this.tester.getSize(chat).height < 100) await this.hideKeyboard();
    await this.h.untilThat(
      "the chat to hold the message",
      () => this.holds(message),
    );
  }

  /// Scrolls the chat up until `finder` is built, then into view.
  Future<void> reveal(Finder finder) async {
    final list = find
        .descendant(
          of: find.byType(BlockListView),
          matching: find.byType(Scrollable),
        )
        .first;
    for (var i = 0; i < 40 && finder.evaluate().isEmpty; i++) {
      await this.tester.drag(list, const Offset(0, 300));
      await this.h.settle(const Duration(milliseconds: 100));
    }
    // Centered, so that the actions under a message are in view too.
    await Scrollable.ensureVisible(finder.evaluate().first, alignment: 0.5);
    await this.h.settle(const Duration(milliseconds: 300));
  }

  /// Scrolls the chat to `finder`, and taps it.
  Future<void> tapInChat(Finder finder) async {
    await this.reveal(finder);
    await this.h.tap(finder);
  }

  /// Opens the newest turn's steps, folded under a line such as "2 steps",
  /// unless `block`, one of them, shows already. They fold as the turn ends,
  /// so it waits for a frame drawn since.
  Future<void> openSteps(Finder block) async {
    await this.h.untilThat(
      "the turn's end",
      () => this.h.store.chat.value?.run == RunView.idle,
    );
    await this.h.pump();
    if (block.evaluate().isNotEmpty) return;
    final steps = this.inChat(find.textContaining(RegExp(r"^\d+ steps?\b")));
    await this.reveal(steps);
    await this.h.tap(steps.last);
    await this.h.until(block);
  }

  /// Does a message's action: from its hover row on a desktop or its row
  /// under a reply, or that row's menu, else from a long press.
  Future<void> messageAction(Finder message, String action) async {
    message = this.inChat(message);
    await this.reveal(message);
    final row = find.ancestor(
      of: message.first,
      matching: find.byType(HoverActions),
    );
    if (row.evaluate().isEmpty) {
      await this.h.longPress(message);
      await this.h.tap(find.text(action));
      return;
    }
    final mouse = await this.tester.createGesture(
      kind: PointerDeviceKind.mouse,
    );
    await mouse.addPointer(location: this.tester.getCenter(message.first));
    await this.h.settle(const Duration(milliseconds: 200));
    final button = find.descendant(
      of: row.first,
      matching: find.byTooltip(action),
    );
    if (button.evaluate().isEmpty) {
      await this.h.tap(
        find.descendant(of: row.first, matching: find.byType(MoreMenu)),
      );
      await this.h.tap(find.text(action));
    } else {
      await this.h.tap(button);
    }
    await mouse.removePointer();
  }

  Finder get settingsHome => find.widgetWithText(TextButton, "Back to chats");
  Finder get settingsDetail => find.widgetWithText(TextButton, "Settings");

  Future<void> openSettings() async {
    await this.h.tap(this.button("Settings"));
    await this.h.until(this.settingsHome);
  }

  /// Opens a detail from its row on the overview.
  Future<void> openSetting(String label) async {
    final overview = find.ancestor(
      of: this.settingsHome,
      matching: find.byType(Scaffold),
    );
    final row = find.descendant(
      of: overview,
      matching: find.widgetWithText(InkWell, label),
    );
    await this.scrollSettingsTo(row);
    await this.h.tap(row.hitTestable());
    await this.h.until(this.settingsDetail.hitTestable());
  }

  Future<void> backToSettings() async {
    while (this.settingsDetail.evaluate().isNotEmpty) {
      final detail = this.settingsDetail.evaluate().first;
      await this.h.tap(this.settingsDetail);
      await this.h.untilGone(
        find.byElementPredicate((e) => identical(e, detail)),
      );
    }
    await this.h.until(this.settingsHome);
  }

  Future<void> closeSettings() async {
    await this.backToSettings();
    await this.h.tap(this.settingsHome);
    await this.h.untilGone(this.settingsHome);
  }

  /// Opens Settings, shoots the entry that deletes the account as `entry` if
  /// given, and opens its confirm screen.
  Future<void> openDeletion({String? entry}) async {
    await this.openSettings();
    await this.scrollSettingsTo(find.text("Delete account"));
    if (entry != null) await this.h.shoot(entry);
    await this.h.tap(find.text("Delete account"));
    await this.h.until(find.text("Delete your account"));
  }

  /// Reveals a row or form control in Settings.
  Future<void> scrollSettingsTo(Finder finder) async {
    await this.h.until(finder);
    await this.tester.ensureVisible(finder.first);
    await this.h.until(finder.hitTestable());
  }

  /// Scrolls the page of type `T` until `finder` is in view: down, or `up`.
  Future<void> scrollPageTo<T>(Finder finder, {bool up = false}) async {
    final scrollables = find.descendant(
      of: find.byType(T),
      matching: find.byType(Scrollable),
    );
    await this.tester.scrollUntilVisible(
      finder,
      up ? -200 : 200,
      scrollable: scrollables.first,
    );
    await this.h.settle(const Duration(milliseconds: 200));
  }

  /// Opens the credit page from the credit line, beside the chats, which a
  /// phone shows once [back] at them.
  Future<void> openCredits() async {
    await this.h.tap(
      find.descendant(
        of: find.byType(CreditsLabel),
        matching: find.byType(Text),
      ),
    );
    await this.h.until(find.byType(CreditsPage));
  }

  /// Opens the chat titled `title`, from the sidebar or the list of chats.
  Future<void> openChat(String title) async {
    await this.h.tap(find.widgetWithText(ListTile, title));
    // Beside the list of chats, the last chat shows until this one does.
    await this.h.untilThat(
      'the chat "$title"',
      () =>
          this.h.store.chat.value?.title == title &&
          this.h.store.blocks.keys.isNotEmpty,
    );
    await this.h.until(find.byType(BlockListView));
    await this.h.settle(const Duration(milliseconds: 800));
  }

  /// Back to the list of chats, on a phone.
  Future<void> back() async {
    if (this.h.wide) return;
    await this.h.tap(this.button("Chats"));
    await this.h.settle();
  }

  /// Signs up, chats, changes the password, locks and unlocks, and signs
  /// out.
  Future<void> newAccount() async {
    final h = this.h;

    // --- Signing up --- //

    await h.until(find.text("Create an account"));
    await h.shoot("01-landing");
    await h.tap(find.text("Create an account"));
    await h.until(find.text("Create your account"));
    await h.shoot("02-sign-up");

    await this.type(this.field("Email"), "satoshi@example.com");
    await this.type(this.field("Password"), "password12");
    await h.until(this.text("weak"));
    await h.shoot("03-sign-up-weak");
    await this.type(this.field("Password"), password);
    await this.type(this.field("Confirm password"), password);
    await h.until(find.text("Strong password"));
    await h.shoot("04-sign-up-strong");

    await h.holdAt(
      "the sign-up at work",
      () => this.working,
      act: () => this.press(find.text("Continue")),
      then: () async {
        await h.until(find.text("Creating your account"));
        await h.until(find.text("Checking your password"));
        await h.shoot("05-working");
      },
    );
    await h.until(find.text("Check your email"));
    await h.shoot("05-check-email");
    await this.type(this.field("Code"), "1234-5678");
    await this.press(find.widgetWithText(FilledButton, "Create account"));
    await h.until(find.text("Save your recovery code"));
    await h.shoot("06-recovery-code");
    await this.press(find.byType(Checkbox));
    await this.press(find.text("Continue"));
    await this.agree(shot: "06-model-consent");

    // --- A chat --- //

    if (!h.wide) {
      await h.until(find.text("Your chats will show here."));
      await h.shoot("07-chats-empty");
      await h.tap(find.text("New chat"));
    }
    // A new account's first chat starts from the opening.
    await h.until(find.textContaining("Nice to meet you."));
    await h.shoot("08-new-chat");

    await h.holdAt(
      "the message on its way",
      () =>
          h.home(HomeKind.cloud)?.state is! WakingHomeState &&
          this.anyBlock((content) => content is PendingSendBlockContent),
      act: () => this.send("Look at my notes"),
      then: () async {
        await h.until(this.text("Sending"));
        await h.shoot("09-pending");
      },
    );
    await h.holdAt(
      "the reply being written",
      () => this.replying,
      then: () async {
        await h.until(find.byType(StreamingDot));
        await h.shoot("10-streaming");
      },
    );
    await h.until(find.widgetWithText(FilledButton, "Allow"));
    await h.shoot("11-approval");
    await h.tap(find.widgetWithText(FilledButton, "Allow"));
    await h.until(this.text("Saved to"));
    await h.untilGone(find.byType(StreamingDot));
    await h.shoot("12-approved");
    // The call shows who answered its approval, and when. Its title is
    // tapped, as the replies around it name its path too.
    final call = this.inChat(
      find.textContaining(RegExp(r"^Wrote\s+~/notes/summary\.md$")),
    );
    await this.openSteps(call);
    await this.reveal(call);
    await h.tap(call);
    await h.until(
      find.textContaining(RegExp(r"^Allowed .*at \d"), findRichText: true),
    );
    await h.shoot("12-approved-call");

    // Stop a long reply.
    await this.send("Write me a long report");
    await h.untilThat(
      "some of the report",
      () => this.anyBlock(
        (content) =>
            content is AssistantBlockContent &&
            content.streaming &&
            content.markdown.length > 5,
      ),
    );
    await h.tap(this.button("Stop"));
    await h.until(find.text("Stopped"));
    await h.shoot("13-stopped");

    // Rewind to the long one: its text comes back to the composer.
    await this.messageAction(
      find.text("Write me a long report"),
      "Go back to before this message",
    );
    await h.until(
      find.descendant(
        of: find.byType(Composer),
        matching: find.text("Write me a long report"),
      ),
    );
    await h.shoot("14-rewound");
    await this.type(this.composerField, "");
    await this.hideKeyboard();

    // Edit the first message: a new branch, whose call this time is denied.
    await this.messageAction(find.text("Look at my notes"), "Edit message");
    await h.until(find.widgetWithText(FilledButton, "Send"));
    await this.type(
      find.descendant(
        of: find.byType(EditMessage),
        matching: find.byType(TextField),
      ),
      "Look at my notes, please",
    );
    await h.shoot("15-editing");
    await this.hideKeyboard();
    await h.tap(find.widgetWithText(FilledButton, "Send"));
    await h.until(find.text("2 / 2"));
    await h.until(find.widgetWithText(OutlinedButton, "Deny"));
    await h.tap(find.widgetWithText(OutlinedButton, "Deny"));
    await h.until(this.text("I won't write the file"));
    await h.untilGone(find.byType(StreamingDot));
    await h.shoot("16-edited");

    // Regenerate the reply: another branch.
    await this.messageAction(
      this.text("I won't write the file"),
      "Regenerate reply",
    );
    await h.until(find.widgetWithText(FilledButton, "Allow"));
    await h.tap(find.widgetWithText(FilledButton, "Allow"));
    await h.until(this.text("Saved to"));
    await h.untilGone(find.byType(StreamingDot));
    await h.shoot("17-regenerated");

    // Fork from the reply: a new chat with the history so far.
    final forked = h.store.chat.value!.id;
    await this.messageAction(this.text("Saved to"), "New chat from here");
    await h.untilThat("the new chat", () {
      final chat = h.store.chat.value?.id;
      return chat != null && chat != forked;
    });
    await h.until(this.inChat(this.text("Saved to")));
    await h.shoot("18-forked");
    await this.back();

    // --- Settings --- //

    await this.openSettings();
    await h.shoot("19-settings");
    await this.openSetting("Password");
    final open = find.widgetWithText(OutlinedButton, "Change password");
    await this.h.tap(open);
    await this.type(this.field("Current password"), password);
    await this.type(this.field("New password"), newPassword);
    await h.until(find.text("Strong password"));
    await this.type(this.field("Confirm new password"), newPassword);
    await this.hideKeyboard();
    final change = find.widgetWithText(FilledButton, "Change password");
    await this.scrollSettingsTo(change);
    await h.tap(change);
    await h.until(find.text("Password changed"));
    await h.shoot("20-password-changed");

    // Lock, then unlock: first with a wrong password.
    await this.backToSettings();
    await this.scrollSettingsTo(find.text("Lock"));
    await h.tap(find.text("Lock"));
    await h.until(find.text("Unlock lexe.bot"));
    await h.shoot("21-locked");
    await this.type(find.byType(TextField), "wrong password");
    await h.holdAt(
      "the unlocking at work",
      () => this.working,
      act: () => this.press(find.text("Unlock")),
      then: () => h.until(find.text("Unlocking")),
    );
    await h.until(this.fieldError());
    await h.shoot("22-unlock-failed");
    await this.type(find.byType(TextField), newPassword);
    await this.press(find.text("Unlock"));
    await h.until(find.text("HOMES"));

    // Sign out.
    await this.openSettings();
    await this.scrollSettingsTo(find.text("Sign out"));
    await h.tap(find.text("Sign out"));
    await h.until(find.text("Sign out of this device?"));
    await h.shoot("23-sign-out");
    await h.tap(find.widgetWithText(FilledButton, "Sign out"));
    await h.until(find.text("Create an account"));
  }

  /// Signs in to the fake's seeded account, pairs its machine home, wakes its
  /// cloud home, and looks through its chats.
  Future<void> seededAccount() async {
    final h = this.h;
    await h.until(find.text("Create an account"));
    await h.tap(find.widgetWithText(OutlinedButton, "Sign in"));
    await this.type(this.field("Email or account number"), "1234567894");
    await this.type(this.field("Password"), password);
    await h.shoot("24-sign-in");
    // The cloud home wakes when the composer takes focus, as on a desktop once
    // signed in, else the user wakes it.
    await h.holdAt(
      "the cloud home waking",
      () => h.home(HomeKind.cloud)?.state is WakingHomeState,
      act: () async {
        await this.press(find.widgetWithText(FilledButton, "Sign in"));
        await this.agree();
        await h.until(find.text("Weekly report"));
        await h.shoot("25-chats");

        // The machine home's line opens Settings at its tile, where it pairs.
        // The cloud home's tile shows the wake, which its line doesn't.
        await h.tap(find.widgetWithText(ListTile, "Work laptop"));
        await h.until(this.settingsDetail);
        await this.backToSettings();
        await this.openSetting("Cloud");
        final wake = find.widgetWithText(OutlinedButton, "Wake now");
        if (wake.evaluate().isNotEmpty) {
          await this.scrollSettingsTo(wake);
          await h.tap(wake);
        }
      },
      then: () async {
        await h.until(this.text("Waking:"));
        await h.shoot("26-waking");
      },
    );

    // Pair the machine home.
    await this.backToSettings();
    await this.openSetting("Work laptop");
    await h.until(find.byType(HomeTile));
    final pair = find.widgetWithText(OutlinedButton, "Pair");
    await this.scrollSettingsTo(pair);
    await h.tap(pair);
    await h.until(find.text("Pair with Work laptop"));
    await this.type(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.byType(TextField),
      ),
      "1111 2222",
    );
    await this.hideKeyboard();
    await h.tap(find.widgetWithText(FilledButton, "Pair"));
    await h.until(this.fieldError(of: find.byType(AlertDialog)));
    await h.shoot("27-pair-failed");
    // The field takes a code again once the wrong one is checked.
    await this.type(
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.byWidgetPredicate(
          (widget) => widget is TextField && (widget.enabled ?? true),
        ),
      ),
      "12345678",
    );
    await this.hideKeyboard();
    await h.tap(find.widgetWithText(FilledButton, "Pair"));
    await h.untilGone(find.byType(AlertDialog));
    await h.until(find.text("Online"));
    await h.shoot("28-paired");
    await this.closeSettings();

    // The seeded chats: markdown, tool calls, and a report with an effect,
    // branches and a failed turn.
    await this.openChat("Three days in Lisbon");
    await h.shoot("29-markdown");
    await this.scrollToTop();
    await h.shoot("30-markdown-top");
    await this.back();
    await this.openChat("Tidy Downloads");
    await h.shoot("31-tools");
    await this.back();
    await this.openChat("Weekly report");
    await h.shoot("32-report");

    if (isDesktop) {
      // A message's context menu, from a click on its words: the line goes
      // on past them, where a click opens none.
      final reply = this.inChat(this.text("Sent to")).first;
      final words = this.tester.getTopLeft(reply) + const Offset(20, 10);
      final mouse = await this.tester.createGesture(
        kind: PointerDeviceKind.mouse,
        buttons: kSecondaryMouseButton,
      );
      await mouse.addPointer(location: words);
      await mouse.down(words);
      await mouse.up();
      await h.until(find.byType(AdaptiveTextSelectionToolbar));
      await h.shoot("33-context-menu");
      await this.tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await mouse.removePointer();
    }

    // The model picker.
    await h.tap(find.byTooltip("Model: DeepSeek V4.1 Flash 1214"));
    await h.shoot("34-models");
    await h.tap(find.text("GLM 5.3").last);
    await h.until(find.byTooltip("Model: GLM 5.3"));
    await this.back();

    // A routine: made, then written by its home.
    await h.tap(this.button("Routines"));
    await h.until(find.text("No routines yet"));
    await h.shoot("35-routines-empty");
    await h.tap(find.text("New routine").last);
    await h.until(find.text("Message to the agent"));
    await this.type(
      this.field("Message to the agent"),
      "Summarize what changed in my notes",
    );
    await this.hideKeyboard();
    await h.shoot("36-routine-editor");
    await h.tap(find.widgetWithText(FilledButton, "Add routine"));
    await h.until(find.text("Summarize what changed in my notes"));
    await h.untilGone(this.text("Waiting for"));
    await h.shoot("37-routines");
  }
}
