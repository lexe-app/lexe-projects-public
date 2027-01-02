// The fake scenarios in this tour, as the app shows them, with a step into
// each that calls for one: the waiting
// list joined, an invite asked for and given, an unfinished sign-up finished, a
// link to reset the account asked for, a mailed code entered, wrong, expired or
// for an email taken, the account's email added, changed, removed or refused,
// or warned of while mail to it isn't getting through, then changed, a message
// sent offline or to a refused log, a cloud home whose wake fails, a halted
// home started over from a chat whose send waits on it, a cloud home that
// can't be reached, with a message sent to it, a cloud home's disk
// with room or almost full, whose warning opens it in Settings, a cloud
// home's desktop, viewed and then under control, a turn whose model says
// nothing for a while, then answers, mail sent without asking
// switched off and on again, then a message the agent remembers, linked to
// what the home remembers in Settings, what lexe.cloud holds while you're
// away and what this device checked of its hosts, a routine that waits for
// a device, a routine's run that waits for you, from its line to its chat, a
// routine's reply you haven't seen, a machine home without a sandbox, with
// approvals on auto, a machine home's update restarted into or refused, a
// wallet connected, refused, left open or disconnected, the plan started,
// due, paused or ended, its method and its renewal changed or refused, extra
// credits bought, each by card, wallet or invoice, the account deleted here,
// refused or deleted elsewhere, the account reset elsewhere, and mail and
// calendar offered in a chat, connected, skipped, broken and connected again,
// refused or disconnected, in the chat and in Settings, a connector's tools
// by kind in Settings, a call that asks
// first because its chat read mail, a press that pays at its card, a chat's
// photos, one in the viewer, and two dropped on its composer, the chats
// searched, a chat's export menus, and an incognito chat, from the menu that
// starts it to its end, and a home that offers none.
// It screenshots each, in light and in dark.
//
// `just run-design <scenario>` runs the app in one.

import 'dart:io' show Directory, File;
import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChargingPaymentState,
        ChatView,
        ConnectingHomeState,
        DiskView,
        HomeKind,
        InvoicePaymentState,
        OnlineHomeState,
        OpenConnectState,
        PaymentState,
        PendingSendBlockContent,
        ReadyPaymentState,
        ReadySessionView,
        RunView,
        SendMode,
        SendView,
        StartingPaymentState,
        UnreachableHomeState,
        WakeStep,
        WakingHomeState,
        WorkingDeletionState;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodCall, StandardMethodCodec;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/route/chat.dart'
    show ChatHeader, ChatPane, NewChatWelcome;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/route/live_view.dart' show LiveViewPage;
import 'package:lexe_bot/route/routines.dart' show RoutinesPage;
import 'package:lexe_bot/route/viewer.dart' show PictureViewer;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/chats.dart'
    show ChatSearchField, ChatTile, ChatsList, SearchHitTile;
import 'package:lexe_bot/widget/components.dart' show ErrorLine, isDesktop;
import 'package:lexe_bot/widget/composer.dart' show Composer, ComposerState;
import 'package:lexe_bot/widget/homes.dart'
    show
        DiskRow,
        HaltNotice,
        HomeLine,
        HomeTile,
        UnreachableNotice,
        haltOf,
        outOfCreditLine;
import 'package:lexe_bot/widget/incognito.dart'
    show
        IncognitoMask,
        IncognitoWelcome,
        MoreNewChats,
        endIncognitoChat,
        incognitoChat,
        newIncognitoChat;
import 'package:lexe_bot/widget/live_stage.dart' show LiveStage;
import 'package:lexe_bot/widget/memory.dart' show HomeMemory;
import 'package:lexe_bot/widget/model_switch.dart' show ModelSwitchWarning;

import 'files_test.dart' show drag;
import 'flow_test.dart' show Tour, password;
import 'harness.dart';

/// Each scenario by name, and what to do and shoot in it.
final Map<String, Future<void> Function(Tour t)> scenarios = {
  "chat_snapshots": (t) => chatSnapshot(t, fails: false),
  "chat_snapshot_fails": (t) => chatSnapshot(t, fails: true),
  "signed_out": (t) async {
    final h = t.h;
    await h.until(find.text("Create an account"));
    await h.shoot("50-signed-out");

    // Asking for a link that resets the account, by the recover form: an
    // address refused, then one answered.
    await t.press(find.text("Recover with a recovery code"));
    await t.hideKeyboard();
    await h.shoot("50-recover");
    await t.press(
      find.text("Lost the recovery code too? Reset the account by email"),
    );
    await t.type(t.field("Email"), "not an address");
    await t.press(find.widgetWithText(FilledButton, "Send the link"));
    await h.until(t.fieldError());
    await h.shoot("50-reset-refused");
    await t.type(t.field("Email"), "user@example.com");
    await t.press(find.widgetWithText(FilledButton, "Send the link"));
    await h.until(t.text("we've mailed a link to the address"));
    await h.shoot("50-reset-mailed");
  },
  "signed_in": (t) async {
    final h = t.h;
    await searchChats(t);
    await ready(t);
    await h.shoot("51-signed-in");
    await t.back();
    await exportChat(t);

    // Deleting the account, from Settings: what it deletes, and a wrong
    // password refused, then "Cancel".
    await t.openDeletion(entry: "38-settings-delete");
    await h.shoot("38-delete-account");
    await deleteAccount(t, "wrong password");
    await h.until(t.fieldError(of: find.byType(AlertDialog)));
    await h.shoot("38-delete-wrong-password");
    await h.tap(find.text("Cancel"));
    await h.untilGone(find.byType(AlertDialog));
    await t.closeSettings();

    // The credit page, and its history's next page.
    await t.openCredits();
    await historyRead(t);
    await h.shoot("72-credits");
    await openCreditDetail(t, "Activity");
    await showCredits(t, find.text("Load more"));
    await h.shoot("73-credits-end");
    // The first press shows the rest of the page read; the next reads on.
    await h.tap(find.text("Load more"));
    await showCredits(t, find.text("Load more"));
    final rows = h.store.creditHistory.value!.entries.length;
    await h.tap(find.text("Load more"));
    await h.untilThat(
      "the next page",
      () => h.store.creditHistory.value!.entries.length > rows,
    );
    await shootCreditsFrom(t, "Load more", "73-credits-more");

    // Stripe's portal, for the saved card, which opens itself.
    await openCreditDetail(t, "Payment methods");
    await pressCredits(t, "Manage on Stripe");
    await h.until(find.widgetWithText(FilledButton, "Manage on Stripe"));
    expect(h.launcher.opened, ["https://portal.invalid/"]);
    await shootCreditsFrom(t, "Payment methods", "85-portal-ready");
    await pressCredits(t, "Close");

    // A wallet connected by Lexe: the options, Zeus's empty paste, the
    // flow's QR code, then the wallet once the fake approves it.
    await pressCredits(t, "Add a payment method");
    await shootCreditsFrom(t, "Payment methods", "44-wallet-options");
    await pressCredits(t, "Zeus");
    await h.until(find.text("Connection string"));
    await shootCreditsFrom(t, "Payment methods", "44-wallet-paste");
    await h.holdAt(
      "the wallet's flow open",
      () => h.store.credits.value?.connect?.state is OpenConnectState,
      act: () => pressCredits(t, "Lexe"),
      then: () async {
        await h.until(find.text("Continue in Lexe"));
        await shootCreditsFrom(t, "Payment methods", "44-wallet-open");
      },
    );
    await h.until(find.text("Disconnect"));
    await shootCreditsFrom(t, "Payment methods", "44-wallet-connected");

    // The plan, which the wallet then renews in the card's place.
    await openCreditDetail(t, "Manage plan");
    await pressCredits(t, "Change");
    await pick(t, "Lexe");
    await shootCreditsFrom(t, "Payment method", "44-wallet-plan");
    await pressCredits(t, "Use Lexe");
    await h.untilSaid("Payment method changed");
    await closeCredits(t);

    // Removing the machine home, once its name is typed.
    await openRemoval(t);
    await confirmRemoval(t);
    await h.untilGone(find.byType(AlertDialog));
    await h.untilGone(t.settingsDetail);
    await h.until(t.settingsHome);
    await h.untilGone(find.widgetWithText(InkWell, "Work laptop"));
    await h.until(find.text("Work laptop removed.").hitTestable());
    // The notice of the payment method lasts a few seconds more.
    await h.untilGone(find.text("Payment method changed"));
    await h.shoot("96-home-removed");

    // Signing out clears the device, which the fake takes a moment over.
    await t.scrollSettingsTo(find.text("Sign out"));
    await h.tap(find.text("Sign out"));
    await h.until(find.text("Sign out of this device?"));
    await h.holdAt(
      "the sign-out at work",
      () => t.working,
      act: () => h.tap(find.widgetWithText(FilledButton, "Sign out")),
      then: () async {
        await h.until(find.text("Clearing this device"));
        await h.shoot("51-signing-out");
      },
    );
    await h.until(find.text("Create an account"));
  },
  "invite_required": (t) async {
    final h = t.h;
    // The server says sign-up needs an invite, so the landing offers the
    // waiting list beside it.
    await h.until(find.text("lexe.bot is invite-only for now."));
    await h.shoot("52-invite-only");
    await t.press(find.text("Join the waiting list"));
    await t.type(t.field("Email"), "new@example.com");
    await t.press(find.widgetWithText(FilledButton, "Join"));
    await h.until(find.text("Check your mail to confirm your place."));
    await t.hideKeyboard();
    await h.shoot("52-waitlist-joined");
    await h.tap(find.byTooltip("Back"));
    await h.until(find.text("lexe.bot is invite-only for now."));
    await t.press(find.text("I have an invite code"));
    await signUp(t, email: "new@example.com", button: "Continue");
    // The server refuses a sign-up without an invite before it mails a
    // code, so the field shows its error, and the email stays.
    final invite = t.field("Invite code");
    await h.until(find.text("Sign-up needs a valid invite code"));
    await t.hideKeyboard();
    await h.shoot("52-invite-asked");
    await t.type(invite, "lexe-friends");
    await t.press(find.text("Continue"));
    await enterCode(t, "Create account");
    await h.until(find.text("Save your recovery code"));
    await h.shoot("53-invite-taken");
  },
  "sign_up_unfinished": (t) async {
    final h = t.h;
    await h.until(find.text("Finish"));
    await h.shoot("54-sign-up-unfinished");
    await h.tap(find.text("Finish"));
    await h.until(find.text("Create your account"));
    await t.press(find.text("Sign up without an email"));
    await h.shoot("55-sign-up-finishing");
    await signUp(t, button: "Finish signing up");
    await h.until(find.text("Save your recovery code"));
    await h.shoot("55-recovery-code-number");
  },
  "code_sign_up": (t) async {
    final h = t.h;
    await h.until(find.text("Check your email"));
    await h.shoot("39-code-sign-up");
    await enterCode(t, "Create account");
    await h.until(find.text("Save your recovery code"));
    await h.shoot("40-recovery-code-email");
  },
  "code_sign_in": (t) async {
    final h = t.h;
    await h.until(find.text("Check your email"));
    await h.shoot("39-code-sign-in");
    // The screen stays up while the client checks the code.
    await h.holdAt(
      "the code being checked",
      () => t.working,
      act: () => enterCode(t, "Sign in"),
      then: () async {
        await h.until(find.text("Contacting lexe.bot"));
        await h.shoot("39-code-checking");
      },
    );
    // Signed in on a new device, the step before its first use there.
    await t.agree(shot: "39-model-consent");
    await ready(t);
  },
  "code_wrong": (t) async {
    await t.h.until(find.text("That code is wrong or has expired."));
    await t.h.shoot("39-code-wrong");
  },
  "code_spent": (t) async {
    final h = t.h;
    await h.until(find.text("Check your email"));
    await enterCode(t, "Sign in");
    await h.until(find.text("That code is wrong or has expired."));
    await t.press(find.text("Send a new code"));
    await h.until(find.text("A new code is on its way."));
    await h.shoot("39-code-resent");
    await enterCode(t, "Sign in");
    await t.agree();
    await ready(t);
  },
  "email_taken": (t) async {
    final h = t.h;
    await h.until(find.text("Check your email"));
    await enterCode(t, "Create account");
    // Back at the form, the address under its field.
    await h.until(find.text("Another account already uses that email"));
    await t.hideKeyboard();
    await h.shoot("39-email-taken");
  },
  "email_none": (t) async {
    final h = t.h;
    await openEmail(t);
    await h.shoot("41-email-none");
    await h.tap(find.widgetWithText(OutlinedButton, "Add"));
    await sendEmailCode(t);
    await t.hideKeyboard();
    await h.shoot("41-email-code");
    await confirmEmail(t, "Add email");
    await h.shoot("41-email-added");
  },
  "email_adding": (t) async {
    await openEmail(t);
    await t.h.shoot("41-email-adding");
  },
  "email_changing": (t) async {
    final h = t.h;
    await openEmail(t);
    await h.shoot("41-email-changing");
    await t.press(find.text("Cancel"));
    await h.shoot("41-email");
    await h.tap(find.widgetWithText(OutlinedButton, "Remove"));
    await h.until(find.text("Remove your email?"));
    await h.shoot("41-email-remove");
    await removeEmail(t, "correct horse");
    await h.until(find.text("None"));
    await h.shoot("41-email-removed");
  },
  "email_refused": (t) async {
    final h = t.h;
    await openEmail(t);
    await h.tap(find.widgetWithText(OutlinedButton, "Change"));
    await t.type(t.field("Email"), "new@example.com");
    await t.press(find.widgetWithText(FilledButton, "Send code"));
    await h.until(t.text("Too many codes were sent"));
    await t.hideKeyboard();
    await h.shoot("41-email-refused");
    await t.press(find.text("Cancel"));
    await h.tap(find.widgetWithText(OutlinedButton, "Remove"));
    await h.until(find.text("Remove your email?"));
    await removeEmail(t, "correct horse");
    await h.until(t.fieldError(of: find.byType(AlertDialog)));
    await h.shoot("41-email-remove-refused");
  },
  "email_undeliverable": (t) async {
    final h = t.h;
    await openEmail(t);
    await h.until(find.textContaining("isn't getting through"));
    await h.shoot("41-email-undeliverable");
    await h.tap(find.widgetWithText(OutlinedButton, "Change"));
    await sendEmailCode(t);
    await confirmEmail(t, "Change email");
    await h.untilGone(find.textContaining("isn't getting through"));
    await h.shoot("41-email-undeliverable-changed");
  },
  "sync_offline": (t) async {
    await t.h.until(t.text("Can't reach lexe.bot"));
    // A phone says why under its chats, which the new chat hides.
    await shootNewChat(t, "56-sync-offline");
    await ready(t);
    await t.send("Look at my notes");
    await t.h.shoot("57-sync-offline-sent");
  },
  "sync_refused": (t) async {
    await ready(t);
    await t.h.shoot("58-sync-refused");
    await t.send("Look at my notes");
    await t.h.shoot("59-sync-refused-sent");

    // Its way to start over: signing out, which asks first.
    await t.h.tap(find.widgetWithText(OutlinedButton, "Sign out"));
    await t.h.until(find.text("Sign out of this device?"));
    await t.h.tap(find.text("Cancel"));
  },
  "cloud_start_failed": (t) async {
    await ready(t);
    // A phone lists the homes on the chats page, not beside the new chat.
    await t.back();
    await t.h.until(t.text("new server failed to start"));
    await t.h.shoot("60-cloud-start-failed");
    await ready(t);
    await t.h.holdAt(
      "the message waiting for the new server",
      () =>
          switch (t.h.home(HomeKind.cloud)?.state) {
            WakingHomeState(:final step) => step == WakeStep.booting,
            _ => false,
          } &&
          t.anyBlock((content) => content is PendingSendBlockContent),
      act: () => t.send("Look at my notes"),
      then: () => t.h.shoot("61-cloud-start-failed-sent"),
    );
  },
  "home_halted": (t) async {
    final h = t.h;
    Finder inPane(Finder finder) =>
        find.descendant(of: find.byType(ChatPane), matching: finder);
    await ready(t);
    await h.untilThat("the halt", () => haltOf(h.home(HomeKind.cloud)) != null);
    final halt = haltOf(h.home(HomeKind.cloud))!;

    // A new chat on it has the notice in the composer's place.
    await h.until(inPane(find.byType(HaltNotice)));
    await h.shoot("99-home-halted-new-chat");
    // A phone lists the homes and chats on the chats page.
    await t.back();
    if (!h.wide) await h.shoot("99-home-halted-chats");

    // So does the chat whose send waits on it.
    await t.openChat("Packing");
    await h.until(t.inChat(t.text("quick answer")));
    await h.shoot("99-home-halted-chat");

    // Starting over asks first, then shows the home connecting, briefly.
    await h.tap(inPane(find.text(halt.action)));
    await h.until(find.text(halt.confirm));
    await h.shoot("99-home-halted-confirm");
    await h.holdAt(
      "the home connecting",
      () => h.home(HomeKind.cloud)?.state is ConnectingHomeState,
      act: () => h.tap(find.widgetWithText(FilledButton, halt.action)),
      then: () async {
        await h.untilGone(find.byType(AlertDialog));
        await h.shoot("99-home-halted-starting-over");
      },
    );

    // Online, the send that waited runs, and the composer is back.
    await h.untilThat(
      "online",
      () => h.home(HomeKind.cloud)?.state is OnlineHomeState,
    );
    await h.untilThat(
      "the reply",
      () =>
          t.inChat(t.text("quick answer")).evaluate().length == 2 &&
          h.store.chat.value?.run == RunView.idle,
    );
    await h.until(find.byType(Composer));
    await h.shoot("99-home-halted-online");
  },
  "home_unreachable": (t) async {
    final h = t.h;
    await ready(t);
    await h.until(t.text("Runs on Cloud"));
    await h.shoot("106-home-unreachable-new-chat");
    // A phone lists the homes on the chats page, not beside the new chat.
    // Its line there asks for nothing, so it has the home's name alone.
    await t.back();
    await h.untilThat(
      "the home out of reach",
      () =>
          h.store.homes.value.any((home) => home.state is UnreachableHomeState),
    );
    await h.until(find.widgetWithText(HomeLine, "Cloud"));
    if (!h.wide) await h.shoot("106-home-unreachable-chats");

    // A message waits on it, with why over the composer, until the home
    // takes it from the log, as it does without this device's session.
    await ready(t);
    await h.holdAt(
      "the message waiting",
      () => t.anyBlock((content) => content is PendingSendBlockContent),
      act: () => t.send("Look at my notes"),
      then: () async {
        await h.until(find.byType(UnreachableNotice));
        await h.shoot("106-home-unreachable-sent");
      },
    );

    await t.back();
    await t.openSettings();
    await t.openSetting("Cloud");
    await t.scrollSettingsTo(within<HomeTile>(find.text("Can't reach")));
    await h.shoot("106-home-unreachable-settings");
  },
  "disk_third_used": (t) async {
    final disk = await shootDisk(t, "100-disk-third-used");
    await t.openSettings();
    await t.openSetting("Cloud");
    await t.scrollSettingsTo(within<DiskRow>(find.text(disk.label)));
    await t.h.shoot("100-disk-third-used-settings");
  },
  "disk_almost_full": (t) async {
    final h = t.h;
    final disk = await shootDisk(t, "101-disk-almost-full");

    // Its warning in the home list opens Settings at the disk.
    final warning = find.text(disk.warning!.title);
    await h.tap(within<HomeLine>(warning));
    await t.scrollSettingsTo(within<DiskRow>(warning));
    await h.shoot("101-disk-almost-full-settings");
  },
  "model_quiet": (t) async {
    final h = t.h;
    ChatView? chat() => h.store.chat.value;
    await ready(t);
    await h.holdAt(
      "the model thinking",
      () => chat()?.run == RunView.thinking && t.holds("A quick one"),
      act: () => t.send("A quick one"),
      then: () async {
        await h.until(within<ChatHeader>(find.textContaining("Thinking")));
        await h.shoot("105-model-quiet-thinking");
      },
    );

    // Quiet for 20 s, it says it still waits for the model, until the answer
    // streams and the turn ends as usual.
    await h.holdAt(
      "the model quiet",
      () => chat()?.modelQuiet ?? false,
      then: () async {
        await h.until(
          within<ChatHeader>(
            find.textContaining("Still waiting for the model"),
          ),
        );
        await h.shoot("105-model-quiet");
      },
    );
    await h.holdAt(
      "the answer",
      () => !chat()!.modelQuiet && t.replying,
      then: () => h.shoot("105-model-quiet-answering"),
    );
    await h.untilThat("the end", () => chat()?.run == RunView.idle);
    await h.shoot("105-model-quiet-answered");
  },
  "send_auto": (t) async {
    final h = t.h;
    SendView? send() => h.store.settings.value?.send;
    await ready(t);
    await t.back();
    await t.openSettings();
    await h.untilThat("send on", () => send()?.mode == SendMode.auto);
    await t.openSetting("Send mail and invites");
    await h.shoot("102-send-auto-on");

    // Off at once, and on again once its question is confirmed.
    await h.tap(find.text("Ask me first").last);
    await h.untilThat("send off", () => send()!.mode == SendMode.ask);
    await h.shoot("102-send-auto-off");
    await h.tap(find.text("Go ahead without asking").last);
    await h.until(find.byType(AlertDialog));
    await h.shoot("102-send-auto-confirm");
    await h.tap(find.widgetWithText(FilledButton, send()!.confirm.action));
    await h.untilGone(find.byType(AlertDialog));
    await h.untilThat("send on", () => send()!.mode == SendMode.auto);
    await t.closeSettings();

    // A message the fake's agent keeps, its call, opened from the turn's one
    // step, and the call's link to what the home remembers in Settings.
    await ready(t);
    await t.send("Please remember I like tea");
    await h.untilThat("the end", () => h.store.chat.value?.run == RunView.idle);
    await t.openSteps(t.inChat(find.textContaining("Remembered:")));
    await h.shoot("108-memory-chat");
    await h.tap(find.text("What your agent remembers"));
    await h.until(find.byType(HomeMemory));
    await h.shoot("108-memory-settings");
    await t.closeSettings();

    // A reply that cites its sources in footnotes, and one with a closing
    // list of them, each at its end.
    Future<void> reply(String message, String text) async {
      await t.send(message);
      await h.until(find.textContaining(text, findRichText: true));
      await h.untilThat(
        "the end",
        () => h.store.chat.value?.run == RunView.idle,
      );
    }

    await reply(
      "Is March a good time for Lisbon? Cite with footnotes.",
      "one day in three",
    );
    await h.shoot("109-footnotes");
    await reply("What's on in Lisbon in March? List your sources.", "Sources:");
    await h.shoot("109-sources");

    // A reply with formulas inline and on lines of their own, one wider than
    // a phone, one in colour, drawn without it, one with a link, left as
    // written, and money beside them: its end, then its start.
    await reply("Show me some formulas.", "shows as written");
    await h.shoot("109-math-end");
    final start = find.textContaining("The roots of", findRichText: true);
    // The chat's list is reversed, so 1.0 puts the start at the top.
    await Scrollable.ensureVisible(start.evaluate().first, alignment: 1.0);
    await h.shoot("109-math-start");

    Future<void> newChat() async {
      await t.back();
      await h.tap(find.text("New chat").first);
      await h.until(find.byType(NewChatWelcome));
    }

    // What a request cost, each in a new chat: a finished turn's on its
    // steps, closed and opened; a reply's with no steps, beside its actions;
    // and a quick reply's, under a credit, none.
    await newChat();
    await t.send("Research Lisbon in March");
    await h.until(t.inChat(t.text("Lisbon is mild in March")));
    await h.untilThat("the end", () => h.store.chat.value?.run == RunView.idle);
    final steps = t.inChat(find.text("2 steps"));
    await t.reveal(steps);
    await h.shoot("111-cost-finished");
    await h.tap(steps);
    final split = find.text("150 credits for searches and 17 for the model.");
    await h.until(split);
    await t.reveal(split);
    await h.shoot("111-cost-opened");
    await newChat();
    await t.send("Mull it over");
    final cost = t.inChat(find.text("Reply cost"));
    await h.until(cost);
    await t.reveal(cost);
    await h.tap(cost);
    await h.until(find.text("About 7 credits."));
    await h.shoot("111-cost-reply");
    await newChat();
    await reply("A quick one", "Here is a quick answer");
    await h.shoot("111-cost-none");

    // A turn's steps folded, each turn in a new chat: a dozen above the note
    // of a turn stopped at its bound with no reply, then a running turn's
    // eleven above its newest.
    await newChat();
    await t.send("Grind through my notes");
    await h.until(find.text("Stopped after 12 steps."));
    await h.shoot("110-steps-stopped");
    await newChat();
    await t.send("Toil through my notes");
    await h.until(find.text("11 steps, 2 failed"));
    await h.shoot("110-steps-running");
  },
  "deposit_kept": (t) async {
    final h = t.h;
    await whileAway(t);
    await h.shoot("62-deposit-kept");

    // What this device checked of the hosts, from the fake's checks.
    await t.scrollSettingsTo(find.text("Measurements").first);
    await h.tap(find.text("Measurements").first);
    await h.shoot("63-verification");

    // The models and web search each have their own measurements.
    final encrypted = find.text(
      "Requests are encrypted to that enclave's key.",
    );
    await h.until(encrypted.at(1));
    for (final service in [encrypted.first, encrypted.at(1)]) {
      final fact = find.ancestor(of: service, matching: find.byType(Column));
      final measurements = find.descendant(
        of: fact.first,
        matching: find.text("Measurements"),
      );
      await t.scrollSettingsTo(measurements);
      await h.tap(measurements);
    }
    await t.scrollSettingsTo(find.text("Web search"));
    await h.shoot("63-verification-search");
    await t.scrollSettingsTo(find.text("The models"));
    await h.shoot("63-verification-models");
  },
  "deposit_earlier": (t) async {
    await whileAway(t);
    await t.h.shoot("64-deposit-earlier");
  },
  "deposit_failed": (t) async {
    final h = t.h;
    await whileAway(t);
    await h.until(t.text("Couldn't give Cloud's key"));
    await h.shoot("66-deposit-failed");

    // A routine on Cloud, whose key lexe.cloud doesn't keep, waits.
    await t.backToSettings();
    await t.openSetting("Routines");
    await addRoutine(t);
    await h.until(t.text("the routine waits for one of your devices"));
    await h.shoot("67-routine-waits");
  },
  "credits_fail": (t) async {
    final h = t.h;
    await ready(t);
    await t.back();
    await t.openCredits();
    await h.untilThat(
      "the failed read",
      () => h.store.creditHistory.value?.error != null,
    );
    await openCreditDetail(t, "Activity");
    await showCredits(t, find.text("Try again"));
    await h.shoot("74-credits-failed");
    await h.tap(find.text("Try again"));
    await h.until(find.text("Refresh"));
    await showCredits(t, find.text("Load more"));
    await h.tap(find.text("Load more"));
    await showCredits(t, find.text("Load more"));
    await h.tap(find.text("Load more"));
    await h.until(find.text("Try again"));
    await showCredits(t, find.text("Try again"));
    await h.shoot("75-credits-more-failed");
    await h.tap(find.text("Try again"));
    await h.untilGone(find.text("Try again"));
  },
  "plan_none": (t) async {
    final h = t.h;
    await shootNewChat(t, "76-plan-none-new-chat");
    await shootCredits(t, "76-plan-none");
    await closeCredits(t);

    // From a new chat, open Credits. Start by card, then cancel and pay
    // with a newly connected wallet.
    await ready(t);
    await seePlanFromChat(t);
    await pressCredits(t, "Start plan");
    await shootCreditsFrom(t, "How do you want to pay?", "76-plan-none-choose");
    await pressCredits(t, "Continue to Stripe");
    await shootCreditsFrom(t, "Waiting for Stripe…", "76-plan-none-waiting");
    await pressCredits(t, "Cancel");
    await pick(t, "Connect a wallet");
    await shootCreditsFrom(t, "Lexe", "76-plan-none-wallets");
    await pressCredits(t, "Lexe");
    await shootCreditsFrom(t, r"Pay $25 with Lexe", "76-plan-none-wallet");
    await pressCredits(t, r"Pay $25 with Lexe");
    await h.untilSaid("Paid. The plan is paid until");
    await closeCredits(t);
    await h.until(find.text("What should we do?"));
    await h.shoot("76-plan-none-started");
  },
  "plan_no_extra": (t) => shootCredits(t, "77-plan-no-extra"),
  "plan_used_up": (t) async {
    await shootNewChat(t, "77-plan-used-up-new-chat");
    await shootCredits(t, "77-plan-used-up");
  },
  "plan_lapsed": (t) async {
    await shootNewChat(t, "78-plan-lapsed-new-chat");
    await shootCredits(t, "78-plan-lapsed");
  },
  "plan_cancelled": (t) async {
    final h = t.h;
    await shootCredits(t, "79-plan-cancelled");

    // Its renewal turned on, then off again, which asks nothing while its
    // months last.
    await openCreditDetail(t, "Manage plan");
    await pressSwitch(t);
    await showCredits(t, t.text("Renews on"));
    await h.shoot("79-plan-resumed");
    await pressSwitch(t);
    await h.until(t.text("The plan ends on"));
    expect(find.byType(AlertDialog), findsNothing);
  },
  "resume_refused": (t) async {
    final h = t.h;
    await openCredits(t);
    // Refused, as the card went elsewhere: an error says why, and the switch
    // has nothing to renew the plan with.
    await openCreditDetail(t, "Manage plan");
    await pressSwitch(t);
    await h.until(t.text("Nothing can renew this plan"));
    await shootCreditsFrom(t, "None yet", "79-resume-refused");
  },
  "delete_fails": (t) async {
    final h = t.h;
    await ready(t);
    await t.back();
    await openRemoval(t);
    await h.shoot("92-remove-home");
    await confirmRemoval(t, remove: false);
    await h.shoot("93-remove-home-matched");
    await h.holdAt(
      "the removal at work",
      () => h.home(HomeKind.machine)?.deletion?.state is WorkingDeletionState,
      act: () => h.tap(find.widgetWithText(FilledButton, "Remove")),
      then: () async {
        await h.until(find.text("Removing…"));
        await h.shoot("94-remove-home-working");
      },
    );
    await h.until(within<AlertDialog>(find.byType(ErrorLine)));
    await h.shoot("95-remove-home-failed");
  },
  "desktop_shown": (t) async {
    final h = t.h;
    await ready(t);
    await t.back();
    await t.openChat("Three days in Lisbon");

    // The chat's Desktop opens its cloud home's desktop, drawn once open.
    await openDesktop(t);
    await h.until(find.text("Take control"));
    await h.shoot("122-desktop-shown");

    await h.tap(find.text("Take control"));
    await h.until(find.text("You have control"));
    await h.shoot("122-desktop-control");
  },
  "no_credit": (t) async {
    final h = t.h;
    await ready(t);
    await t.back();

    // The cloud home's row says why it doesn't wake.
    const warning = "Credit below zero";
    final home = find.widgetWithText(HomeLine, warning);
    final scroll = within<ChatsList>(find.byType(Scrollable));
    await h.untilThat(
      "the cloud home's credit warning",
      () => h.store.homes.value.any(
        (home) => outOfCreditLine(home, h.store.readCredit) == warning,
      ),
    );
    await h.until(scroll);
    await t.tester.scrollUntilVisible(home, 100, scrollable: scroll.first);
    final row = home.hitTestable();
    await h.until(row);
    await h.shoot("89-no-credit-home");

    // The row opens the home's detail, which links to Credits.
    await h.tap(row);
    final credits = within<HomeTile>(
      find.widgetWithText(OutlinedButton, "See your credit"),
    );
    await t.scrollSettingsTo(credits);
    await h.tap(credits.hitTestable());
    await h.until(find.byType(CreditsPage));
    await historyRead(t);
    await h.shoot("91-no-credit-page");

    // Its server takes cards alone, and one is saved.
    await openCreditDetail(t, "Payment methods");
    await h.until(within<CreditsPage>(t.text("Visa ending in")));
    await shootCreditsFrom(t, "Payment methods", "91-no-credit-no-wallet");
    expect(
      within<CreditsPage>(find.text("Add a payment method")),
      findsNothing,
    );
  },
  "plan_comped": (t) => shootCredits(t, "80-plan-comped"),
  "checkout_paid": (t) async {
    final h = t.h;
    await checkout(
      t,
      starting: "81-checkout-starting",
      ready: "81-checkout-ready",
    );
    await h.untilSaid("Paid. The plan is paid until");
    await showCredits(t, t.text("Renews on"));
    await h.shoot("82-checkout-paid");

    // Extra credits, once the plan is paid, for an amount typed.
    await pressCredits(t, "Buy extra credits");
    await t.type(t.field("Amount"), "40");
    await t.hideKeyboard();
    await showCredits(t, t.field("Amount"));
    await h.shoot("86-extra-form");
    await h.holdAt(
      "Stripe's page",
      paymentIs<ReadyPaymentState>(t),
      act: () => pressCredits(t, "Continue to Stripe"),
      then: () async {
        await shootCreditsFrom(t, "Continue on Stripe", "87-extra-ready");
        final page = h.launcher.opened.last;
        expect(page, startsWith("https://checkout.invalid/pay/"));
      },
    );
    await h.untilSaid("Paid. 40,000 credits were added.");
    await shootCreditsFrom(t, "Buy extra credits", "88-extra-paid");
  },
  "checkout_fails": (t) async {
    await checkout(t);
    await shootCreditsFrom(
      t,
      r"Your $25 card payment didn't go through.",
      "83-checkout-failed",
    );
  },
  "checkout_expires": (t) async {
    await checkout(t);
    await showCredits(t, t.text("The payment page expired."));
    await t.h.shoot("84-checkout-expired");
  },
  "routine_waits": (t) async {
    final h = t.h;
    await h.until(find.byTooltip("Waiting for you"));
    await h.shoot("97-routine-waits-chats");

    // Its line links to the chat its run waits in.
    await h.tap(t.button("Routines"));
    await h.until(t.text("Waiting for you since"));
    await h.shoot("97-routine-waits-routines");
    await h.tap(t.text("Waiting for you since"));
    await h.untilGone(find.byType(RoutinesPage));
    await h.until(find.byType(BlockListView));
    await h.shoot("97-routine-waits-chat");
  },
  "routine_missed": (t) async {
    final h = t.h;
    await h.untilThat(
      "the account",
      () => h.store.session.value is ReadySessionView,
    );
    await h.shoot("98-routine-missed-chats");
    await h.tap(t.button("Routines"));
    await h.until(t.text("The routine won't run"));
    await h.shoot("98-routine-missed-routines");
  },
  "routine_replied": (t) async {
    final h = t.h;
    await h.until(find.byTooltip("New reply"));
    await h.shoot("98-routine-replied-chats");
  },
  "computer_deleted": (t) =>
      shootComputer(t, "99-computer-deleted", "comes with the plan"),
  "computer_deleted_active": (t) =>
      shootComputer(t, "99-computer-deleted-active", "when you next use Cloud"),
  "computer_new": (t) =>
      shootComputer(t, "99-computer-new", "Cloud has a new computer"),
  "wallet_connected": (t) async {
    final h = t.h;
    await shootWallet(t, "46-wallet-ready", "Disconnect");
    await openCreditDetail(t, "Manage plan");
    await shootCreditsFrom(t, "Manage plan", "46-wallet-plan");
    await closeCredits(t);

    // Deleting the account, which names the wallet, then signs out.
    await t.openDeletion();
    await h.shoot("38-delete-account-wallet");
    await deleteAccount(t, password);
    await h.until(find.text("Your account was deleted."));
    await h.shoot("38-deleted");
  },
  "delete_payment_pending": (t) async {
    await ready(t);
    await t.back();
    await t.openDeletion();
    await deleteAccount(t, password);
    await t.h.until(
      find.text("A payment is under way. Try again in a few minutes."),
    );
    await t.h.shoot("38-delete-payment-pending");
  },
  "deleted_elsewhere": (t) async {
    await t.h.until(find.text("This account was deleted."));
    await t.h.shoot("38-deleted-elsewhere");
  },
  "reset_elsewhere": (t) async {
    await t.h.until(t.text("Sign in with the account's new password."));
    await t.h.shoot("38-reset-elsewhere");
  },
  "wallet_retrying": (t) =>
      shootWallet(t, "46-wallet-retrying", "Trying again"),
  "wallet_revoked": (t) =>
      shootWallet(t, "46-wallet-revoked", "This connection was revoked"),
  "wallet_expired": (t) =>
      shootWallet(t, "46-wallet-expired", "This connection ended"),
  "connect_rejected": (t) =>
      shootConnect(t, "45-connect-rejected", "declined the request"),
  "connect_expires": (t) =>
      shootConnect(t, "45-connect-expired", "The request timed out"),
  "wallet_charge_slow": (t) async {
    final h = t.h;
    // The plan, paid from the wallet on a new chat, which then becomes the
    // welcome as the cloud home wakes with no tap.
    await ready(t);
    await seePlanFromChat(t);
    await pressCredits(t, "Start plan");
    await shootCreditsFrom(t, "How do you want to pay?", "47-wallet-plan");
    await shootCharging(t, r"Pay $25 with Lexe", "47-wallet-charging");
    await h.holdAt(
      "the home waking",
      () => h.home(HomeKind.cloud)?.state is WakingHomeState,
      act: () => closeCredits(t),
      then: () async {
        await h.until(find.text("What should we do?"));
        await h.shoot("47-wallet-paid-new-chat");
      },
    );

    // The credit page shows it paid.
    await t.back();
    await t.openCredits();
    await h.until(t.text("Renews on"));
    await h.shoot("47-wallet-paid");
  },
  "wallet_charge_fails": (t) async {
    await openCredits(t);
    await pressCredits(t, "Start plan");
    await pressCredits(t, r"Pay $25 with Lexe");
    await shootCreditsFrom(
      t,
      r"Your $25 payment from Lexe didn't go through.",
      "47-wallet-charge-failed",
    );
  },
  "invoice_paid": (t) async {
    final h = t.h;
    await payInvoice(t, shot: "48-invoice");
    await h.untilSaid("Paid. 25,000 credits were added.");
    await shootCreditsFrom(t, "Buy extra credits", "48-invoice-paid");
  },
  "invoice_expires": (t) async {
    await payInvoice(t);
    await shootCreditsFrom(
      t,
      "This invoice expired unpaid.",
      "48-invoice-expired",
    );
  },
  "methods": (t) async {
    final h = t.h;
    await shootCredits(t, "111-methods");
    await openCreditDetail(t, "Payment methods");
    await shootCreditsFrom(t, "Payment methods", "111-methods-list");

    // The plan's method, changed to the saved card, then back to a wallet.
    await openCreditDetail(t, "Manage plan");
    await pressCredits(t, "Change");
    await pick(t, "Visa ending in 4242");
    await shootCreditsFrom(t, "Payment method", "111-methods-change");
    await pressCredits(t, "Use Visa ending in 4242");
    await h.untilSaid("Payment method changed");
    await shootCreditsFrom(t, "Payment method", "111-methods-changed");
    await pressCredits(t, "Change");
    await pick(t, "Alby Hub");
    await pressCredits(t, "Use Alby Hub");
    await h.untilGone(find.text("Use Alby Hub"));
    await showCredits(t, t.text(r"Alby Hub pays $25"));

    // Extra credits, from the wallet picked for them.
    await pressCredits(t, "Buy extra credits");
    await shootCreditsFrom(t, "Pay with", "111-methods-extra");
    await pressCredits(t, r"Pay $25 with Coinos");
    await h.untilSaid("Paid. 25,000 credits were added.");
    await showCredits(t, find.text("37,345"));

    // The plan's wallet disconnected: nothing renews the plan.
    await pressCredits(t, "Disconnect");
    await h.until(find.text("Disconnect Alby Hub?"));
    await h.shoot("111-methods-disconnect");
    await h.tap(find.widgetWithText(FilledButton, "Disconnect"));
    await showCredits(t, t.text("Paid until"));
    await h.shoot("111-methods-disconnected");
  },
  "methods_no_plan": (t) async {
    final h = t.h;
    await shootCredits(t, "112-methods-no-plan");

    // The plan, started from the wallet connected before.
    await pressCredits(t, "Start plan");
    await shootCreditsFrom(
      t,
      "How do you want to pay?",
      "112-methods-no-plan-choose",
    );
    await pressCredits(t, r"Pay $25 with Alby Hub");
    await h.untilSaid("Paid. The plan is paid until");
    await h.until(t.text("Renews on"));
    await shootCreditsFrom(t, "Manage plan", "112-methods-no-plan-started");
  },
  "plan_extra_in_use": (t) => shootCredits(t, "113-plan-extra-in-use"),
  "plan_renewal_off": (t) async {
    final h = t.h;
    await shootCredits(t, "114-plan-renewal-off");

    // The wallet whose connection ended, connected again by a string pasted
    // in its row.
    await openCreditDetail(t, "Payment methods");
    await shootCreditsFrom(t, "Payment methods", "114-wallet-ended");
    await pressCredits(t, "Connect again");
    await pressCredits(t, "Zeus");
    await t.type(
      t.field("Connection string"),
      "nostr+walletconnect://wallet.invalid",
    );
    await t.hideKeyboard();
    await shootCreditsFrom(t, "Payment methods", "114-wallet-paste");
    await pressCredits(t, "Connect");
    await h.untilGone(t.text("This connection ended"));
    expect(t.field("Connection string"), findsNothing);
    await shootCreditsFrom(t, "Payment methods", "114-wallet-again");
  },
  "plan_due": (t) async {
    final h = t.h;
    await shootCredits(t, "115-plan-due");

    // Turning its renewal off now ends it, which it asks first.
    await openCreditDetail(t, "Manage plan");
    await pressSwitch(t);
    await h.until(find.text("End the plan now?"));
    await h.shoot("115-plan-due-end");
    await h.tap(find.text("Cancel"));
    await h.untilGone(find.byType(AlertDialog));

    // Tried again now, and paid.
    await shootCharging(t, "Retry now", "115-plan-due-charging");
    await h.untilSaid("Paid. The plan is paid until");
    await showCredits(t, t.text("Renews on"));
    await h.shoot("115-plan-due-paid");
  },
  "plan_due_card": (t) async {
    final h = t.h;
    await shootCredits(t, "116-plan-due-card");

    // Paid at once by the card, with no page of Stripe's.
    await openCreditDetail(t, "Manage plan");
    await pressCredits(t, "Retry now");
    await h.untilSaid("Paid. The plan is paid until");
    expect(h.launcher.opened, isEmpty);
  },
  "plan_paused": (t) async {
    final h = t.h;
    await shootNewChat(t, "117-plan-paused-new-chat");
    await shootCredits(t, "117-plan-paused");

    // What is due, paid by another wallet.
    await openCreditDetail(t, "Manage plan");
    await pressCredits(t, "Change");
    await pick(t, "Coinos");
    await shootCreditsFrom(t, "Payment method", "117-plan-paused-change");
    await pressCredits(t, r"Pay $25 with Coinos");
    await h.untilSaid("Paid. The plan is paid until");
  },
  "plan_retry_fails": (t) async {
    await openCredits(t);
    await openCreditDetail(t, "Manage plan");
    await pressCredits(t, "Retry now");
    await showCredits(t, find.text("We tried just now."));
    await shootCreditsFrom(t, "Retry now", "118-plan-retry-failed");
  },
  "plan_ended": (t) async {
    final h = t.h;
    await shootNewChat(t, "119-plan-ended-new-chat");
    await shootCredits(t, "119-plan-ended");

    // Restarted from the wallet that can pay; the plan's can't.
    await pressCredits(t, "Restart plan");
    await shootCreditsFrom(
      t,
      "How do you want to pay?",
      "119-plan-ended-choose",
    );
    await pressCredits(t, r"Pay $25 with Coinos");
    await h.untilSaid("Paid. The plan is paid until");
    await h.until(t.text("Renews on"));
  },
  "wallet_waits": (t) async {
    final h = t.h;
    await openCredits(t);

    // A pending wallet flow is still open when a new chat reopens Credits.
    await pressCredits(t, "Start plan");
    await pick(t, "Connect a wallet");
    await pressCredits(t, "Lexe");
    await h.until(find.text("Continue in Lexe"));
    await shootCreditsFrom(t, "Continue in Lexe", "121-wallet-waits");
    await closeCredits(t);
    await ready(t);
    await seePlanFromChat(t);
    await showCredits(t, find.text("Continue in Lexe"));

    // "Cancel" ends the flow, then closes the chooser.
    await pressCredits(t, "Cancel");
    await h.untilGone(within<CreditsPage>(find.text("Continue in Lexe")));
    await pressCredits(t, "Cancel");
    await openCreditDetail(t, "Plan details");
    await showCredits(t, find.text("Start the plan"));
  },
  "sandbox_in_force": (t) async {
    await homesWith(t, "runs programs in a sandbox", home: "Work laptop");
    await t.h.shoot("69-sandbox-in-force");
  },
  "sandbox_off": (t) async {
    final h = t.h;
    await homesWith(t, "runs programs without a sandbox", home: "Work laptop");
    await h.shoot("70-sandbox-off");
    await t.backToSettings();
    await t.openSetting("Before it changes things");
    await h.tap(find.text("Go ahead without asking"));
    await h.until(t.text("still ask"));
    await h.shoot("71-sandbox-off-auto");
  },
  "update_ready": (t) async {
    final h = t.h;
    await shootUpdate(t, "103-update-ready");

    // Restarting says so, for only a moment, then the laptop connects and
    // comes back with no update.
    await h.holdAt(
      "the laptop restarting",
      () => h.home(HomeKind.machine)?.update?.restarting ?? false,
      act: () => h.tap(find.text("Restart to update")),
      then: () async {
        await h.until(find.text("Restarting"));
        await h.shoot("103-update-restarting");
      },
    );
    await h.untilThat("back online", () {
      final laptop = h.home(HomeKind.machine);
      return laptop?.state is OnlineHomeState && laptop?.update == null;
    });
    await h.shoot("103-update-restarted");
  },
  "update_refused": (t) async {
    final h = t.h;
    await shootUpdate(t, "104-update-refused");
    await h.tap(find.text("Restart to update"));
    await h.until(find.byType(SnackBar));
    await h.until(find.text("Restart to update"));
    await h.shoot("104-update-refused");
  },
  "connections_none": (t) async {
    final h = t.h;
    await ready(t);
    // The step before the sign-in, which Cancel closes.
    const step = "Connect a Google account";
    await shootConnections(
      t,
      "76-connections-none-settings",
      then: () async {
        // Google's Connect, which names the step it opens.
        final connect = find.byWidgetPredicate(
          (widget) => widget is Text && widget.semanticsLabel == step,
        );
        await t.scrollSettingsTo(connect);
        await h.tap(connect);
        await t.scrollSettingsTo(find.text(step));
        await h.shoot("76-connections-none-settings-step");
        // The step stays where the list was, so on a phone its buttons are
        // below what shows.
        final cancel = find.text("Cancel");
        await t.scrollSettingsTo(cancel);
        await h.tap(cancel);
        await h.untilGone(find.text(step));
      },
    );
    await offer(t, "Find Acme's invoice in my mail", "Connect your mail");
    await h.shoot("76-connections-none-card");
    // The step opens with the keyboard still up from the message, and
    // brings its buttons into view above it.
    await t.tapInChat(find.text("Continue with Google"));
    await h.until(find.text(step));
    await h.shoot("76-connections-none-card-step-keyboard");
    await h.tap(find.text("Cancel"));
    await h.untilGone(find.text(step));
    // Then the whole step, with the keyboard down.
    await t.hideKeyboard();
    await t.tapInChat(find.text("Continue with Google"));
    await h.until(find.text(step));
    await h.shoot("76-connections-none-card-step");
    // Nothing opens before the user agrees.
    expect(h.launcher.opened.isEmpty, isTrue);
    await h.holdAt(
      "the sign-in open",
      () => h.home(HomeKind.cloud)?.connect.flow?.state is OpenConnectState,
      act: () => t.tapInChat(find.text("Agree and continue")),
      then: () async {
        await h.until(find.text("Finish signing in at Google."));
        await h.shoot("76-connections-none-open");
        // The sign-in opened itself, once: a fake's, which isn't printed.
        expect(h.launcher.opened.length, 1);
      },
    );
    await h.until(find.text("Connected user@example.com"));
    await h.shoot("76-connections-none-connected");
    await shootConnections(t, "76-connections-none-settings-connected");
  },
  "bots": (t) async {
    final h = t.h;
    Set<String> bots() => {
      for (final chat in h.store.chats.value)
        if (chat.bot != null) chat.id,
    };
    await h.untilThat("the bots", () => bots().length == 2);
    final before = bots();
    for (final (i, (entry, task, shot)) in [
      ("Show the first chat again", "robot vacuums", "124-debug-opening"),
      ("Show it as a free account", "weekend in Lisbon", "124-debug-free"),
    ].indexed) {
      await openDebug(t, shoot: i == 0);
      await h.tap(find.text(entry));
      await h.until(find.textContaining(task));
      await h.shoot(shot);
      await t.send("A quick fact");
      expect(h.store.chat.value!.bot, isNull);
      expect(bots(), before);
      await t.back();
      await h.tap(find.text("New chat"));
      await h.until(find.text("What should we do?"));
      await t.back();
    }
  },
  "free_day_spent": (t) async {
    await openDebug(t);
    await t.h.until(t.text("Out of credits. More "));
    await t.h.shoot("124-debug-blocked");
  },
  // An account's first chat starts from the opening, whose connect line
  // gives way to the steps, for mail alone.
  "first_chat": (t) async {
    final h = t.h;
    await ready(t);
    await h.until(find.textContaining("Nice to meet you."));
    await h.shoot("123-first-chat");
    await t.press(find.textContaining("Or connect your mail"));
    await h.until(find.text("Connect a new account"));
    await h.shoot("123-first-chat-connect");
  },
  "first_chat_free": (t) async {
    final h = t.h;
    await ready(t);
    await h.until(find.text("Plan a long weekend in Lisbon for two"));
    await h.shoot("123-first-chat-free");
  },
  "mail_connected": (t) async {
    final h = t.h;
    await ready(t);
    // A new chat past the first, whose suggestions lead with mail's.
    await h.shoot("123-second-chat");
    await shootConnections(
      t,
      "76-mail-connected-settings",
      then: () async {
        await h.tap(find.text("Disconnect"));
        await h.until(find.byType(AlertDialog));
        await h.shoot("76-mail-connected-disconnect");
        await h.tap(find.widgetWithText(FilledButton, "Disconnect"));
        await h.until(find.text("Disconnected"));
        await h.shoot("76-mail-connected-disconnected");
      },
    );
    await offer(t, "What's on my calendar this week?", "Connect your calendar");
    await h.shoot("76-mail-connected-card");
  },
  // Its connection grants nothing while broken, so the offer waits, and
  // connecting the account again repairs it.
  "connection_broken": (t) async {
    final h = t.h;
    await ready(t);
    await shootConnections(
      t,
      "76-connection-broken-settings",
      account: "user@example.com",
    );
    await offer(t, "Find Acme's invoice in my mail", "Connect your mail");
    await h.shoot("76-connection-broken-card");
    await t.tapInChat(find.text("Continue with Google"));
    await t.tapInChat(find.text("Agree and continue"));
    await h.until(find.text("Connected user@example.com"));
    await h.shoot("76-connection-broken-connected");
    await shootConnections(
      t,
      "76-connection-broken-settings-connected",
      account: "user@example.com",
    );
  },
  "connectors_connected": (t) async {
    await ready(t);
    await t.back();
    await t.openSettings();
    await t.openSetting("HEY");
    final sends = find.text("Sends (1)");
    await t.scrollSettingsTo(sends);
    await t.h.tap(sends);
    await t.scrollSettingsTo(find.text("Send an email"));
    await t.h.shoot("126-connector-tools");
  },
  // A turned photo and three pictures in a chat, the photo in the viewer,
  // and two pictures dropped on the composer.
  "photos": (t) async {
    final h = t.h;
    await ready(t);
    await t.back();
    await t.openChat("A mug for the office");
    // The chat opens at its end, on the three pictures, with the mug above
    // them, out of a phone's view.
    bool shown(String name) =>
        drawn(find.bySemanticsLabel("Picture $name")) == 1;
    await h.untilThat(
      "the pictures",
      () => ["blue.png", "green.png", "red.png"].every(shown),
    );
    await h.shoot("125-photos-three");
    final mug = find.bySemanticsLabel("Picture my-mug.jpg");
    await t.reveal(mug);
    await h.untilThat("the mug", () => shown("my-mug.jpg"));
    await h.shoot("125-photos-one");

    await h.tap(mug);
    await h.untilThat(
      "the viewer's photo",
      () => drawn(find.byType(PictureViewer)) == 1,
    );
    await h.shoot("125-photos-viewer");
    await h.tap(find.byTooltip("Close"));
    await h.untilGone(find.byType(PictureViewer));

    final folder = Directory.systemTemp.createTempSync("photos");
    addTearDown(() => folder.deleteSync(recursive: true));
    final paths = [
      await drawPicture("${folder.path}/sea.png", const Color(0xFF3B82C4)),
      await drawPicture("${folder.path}/sand.png", const Color(0xFFD9B26F)),
    ];
    if (isDesktop) {
      await dropFiles(h, find.byType(ChatPane), paths);
    } else {
      final composer = h.tester.state<ComposerState>(find.byType(Composer));
      await composer.take([for (final path in paths) XFile(path)]);
    }
    await h.until(find.byTooltip("Remove sand.png"));
    await h.untilGone(find.bySemanticsLabel("Uploading"));
    await h.shoot("125-photos-composer");
  },
  "connection_flow_open": (t) async {
    final h = t.h;
    await ready(t);
    await shootConnections(t, "76-connection-flow-open-settings");
    await offer(t, "Find Acme's invoice in my mail", "Connect your mail");
    await h.until(find.text("Finish signing in at Google."));
    await h.shoot("76-connection-flow-open-card");
    // Started before the app, it waits for a tap.
    expect(h.launcher.opened.isEmpty, isTrue);
  },
  "connections_unavailable": (t) async {
    final h = t.h;
    await ready(t);
    await shootConnections(t, "76-connections-unavailable-settings");
    await offer(t, "Find Acme's invoice in my mail", "Connect your mail");
    await h.shoot("76-connections-unavailable-card");
  },
  "offer_waiting": (t) async {
    final h = t.h;
    await ready(t);
    await t.back();
    await t.openChat("Acme's invoice");
    await h.until(find.text("Connect your mail"));
    await t.reveal(find.text("Connect your mail"));
    await h.shoot("76-offer-waiting-card");
    // A message moves past it, and another offer is answered Not now.
    await t.send("Never mind that");
    await h.until(find.text("Skipped"));
    await h.until(t.text("leaving that"));
    await h.shoot("76-offer-waiting-skipped");
    await offer(t, "Look in my mail after all", "Connect your mail");
    await t.tapInChat(find.widgetWithText(OutlinedButton, "Not now"));
    await h.untilGone(find.text("Connect your mail"));
    await h.shoot("76-offer-waiting-not-now");
    await shootConnections(t, "76-offer-waiting-settings");
  },
  // The card says why, and what it adds to the calendar's account.
  "offer_adding": (t) async {
    final h = t.h;
    await ready(t);
    await t.back();
    await t.openChat("Acme's invoice");
    final adds = find.text(
      "user@example.com is connected for calendar. This adds mail.",
    );
    await h.until(adds);
    await t.reveal(find.text("Connect your mail"));
    await h.shoot("76-offer-adding-card");
  },
  // The card says why it asks, though the mode runs commands unasked.
  "sandbox_off_waiting": (t) async {
    final h = t.h;
    await ready(t);
    await t.back();
    await t.openChat("This week's notes");
    final why = find.text(
      "This computer runs commands outside a sandbox, so the agent asks first.",
    );
    await h.until(why);
    await t.reveal(why);
    await h.shoot("107-sandbox-off-waiting-card");
  },
  // The card names the press and the shop's host, then what it settles.
  "paying_press_waiting": (t) async {
    final h = t.h;
    await ready(t);
    await t.back();
    await t.openChat("A USB-C cable");
    final why = find.text("This commits your money. It can't be taken back.");
    await h.until(why);
    await t.reveal(why);
    await h.shoot("123-paying-press-waiting-card");
  },
  "connection_fails": (t) async {
    final h = t.h;
    await ready(t);
    await shootConnections(t, "76-connection-fails-settings");
    await offer(t, "Find Acme's invoice in my mail", "Connect your mail");
    await t.tapInChat(find.text("Continue with Google"));
    await t.tapInChat(find.text("Agree and continue"));
    await h.until(
      find.text("You said no at Google, so nothing was connected."),
    );
    await h.shoot("76-connection-fails-card");
  },
  "connection_expires": (t) async {
    final h = t.h;
    await ready(t);
    await shootConnections(t, "76-connection-expires-settings");
    await offer(t, "Find Acme's invoice in my mail", "Connect your mail");
    await t.tapInChat(find.text("Continue with Google"));
    await t.tapInChat(find.text("Agree and continue"));
    await h.until(
      find.text(
        "The sign-in at Google took too long. Choose "
        "Google again to start over.",
      ),
    );
    await h.shoot("76-connection-expires-card");
  },
  "incognito": incognitoChats,
  // A home that runs, and offers no incognito chats.
  "privacy_model_choice": (t) async {
    final h = t.h;
    await h.untilThat(
      "a home online",
      () => h.store.homes.value.any((home) => home.state is OnlineHomeState),
    );
    await h.until(find.text("New chat"));
    expect(h.store.homes.value.any((home) => home.incognito), isFalse);
    expect(find.byType(MoreNewChats), findsNothing);
    await h.shoot("127-incognito-not-offered");
  },
};

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  logger.init();

  // All, or those `--dart-define=LEXE_BOT_SCENARIOS=<name>,...` names.
  const named = String.fromEnvironment("LEXE_BOT_SCENARIOS");
  final names = named.isEmpty ? scenarios.keys.toList() : named.split(",");

  for (final themeMode in themeModes) {
    for (final scenario in names) {
      testWidgets("$scenario, ${themeMode.name}", (tester) async {
        final tour = scenarios[scenario];
        if (tour == null) fail("No scenario $scenario");
        sizeWindow(tester);
        if (scenario == "chat_snapshots" || scenario == "chat_snapshot_fails") {
          tester.platformDispatcher.textScaleFactorTestValue = double.parse(
            const String.fromEnvironment(
              "LEXE_BOT_SNAPSHOT_SCALE",
              defaultValue: "1",
            ),
          );
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        }
        final fake = FakeClient(scenario: scenario);
        final h = Harness.fake(tester, themeMode: themeMode, fake: fake);
        await h.start();
        await tour(Tour(h));
      });
    }
  }
}

Future<void> chatSnapshot(Tour t, {required bool fails}) async {
  final h = t.h;
  final tester = h.tester;
  final name = fails ? "snapshot-fails" : "snapshot";
  await h.until(find.text("Saturday river walk"));
  await t.openChat("Saturday river walk");
  await h.untilThat("snapshot publication is available", () {
    final home = h.store.chat.value?.home;
    return home != null && h.store.home(home)?.sharesSnapshots == true;
  });
  final menu = find.byTooltip("More for this reply").hitTestable();
  await h.until(menu);
  await h.tap(menu.last);
  await h.tap(find.text("Share snapshot"));
  await h.until(find.text("6 of 6 messages"));
  await h.shoot("$name-review");

  final selection = find.descendant(
    of: find.byKey(const ValueKey("snapshot messages")),
    matching: find.byType(Scrollable),
  );
  final lunch = find.widgetWithText(
    CheckboxListTile,
    "Where could we stop for lunch?",
  );
  await tester.scrollUntilVisible(lunch, 160, scrollable: selection);
  await tester.pump();
  await h.tap(lunch);
  await h.untilThat(
    "the lunch question is unticked",
    () =>
        h.store.chat.value?.snapshot?.messages.any(
          (message) =>
              message.excerpt == "Where could we stop for lunch?" &&
              !message.included,
        ) ??
        false,
  );
  if (!h.wide) {
    final preview = find.text("Markdown preview");
    await tester.scrollUntilVisible(preview, 160, scrollable: selection);
  }
  await h.shoot("$name-preview");
  await h.tap(find.widgetWithText(FilledButton, "Share"));
  if (fails) {
    await h.until(find.text("Couldn't share this snapshot. Try again."));
    await h.shoot("$name-error");
    await h.tap(find.widgetWithText(TextButton, "Cancel"));
  } else {
    await h.until(find.text("Snapshot shared"));
    await h.until(find.text("Copy link"));
    await h.shoot("$name-shared");
    await h.tap(find.widgetWithText(TextButton, "Done"));
  }

  final title = fails
      ? "Open a message’s menu and choose Share snapshot."
      : "Chat snapshot";
  await h.tap(find.byTooltip("Chat actions"));
  await h.tap(find.text("Shared links"));
  await h.until(find.text(title));
  await h.shoot("$name-chat-links");
  await h.tap(find.widgetWithText(TextButton, "Done"));

  await t.back();
  await t.openSettings();
  await t.openSetting("Shared links");
  await h.until(find.text(title));
  await h.shoot("$name-settings-links");
}

/// Opens Debug from the version line at the foot of Settings.
Future<void> openDebug(Tour t, {bool shoot = false}) async {
  final h = t.h;
  await h.untilThat("settings", () => h.store.settings.value != null);
  await t.openSettings();
  final version = find.text(h.store.settings.value!.version);
  await t.scrollSettingsTo(version);
  if (shoot) await h.shoot("124-settings-version");
  for (var i = 0; i < 5; i++) {
    await h.tester.tap(version);
  }
  await h.until(find.text("Show the first chat again"));
  await h.settle();
  if (shoot) await h.shoot("124-debug");
}

/// How many pictures under `within` are drawn.
int drawn(Finder within) => find
    .descendant(of: within, matching: find.byType(RawImage))
    .evaluate()
    .where((element) => (element.widget as RawImage).image != null)
    .length;

/// Writes a PNG of `color`, 640 by 480, to `path`, and gives `path`.
Future<String> drawPicture(String path, Color color) async {
  final recorder = ui.PictureRecorder();
  Canvas(recorder).drawColor(color, BlendMode.src);
  final image = await recorder.endRecording().toImage(640, 480);
  final png = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  await File(path).writeAsBytes(png!.buffer.asUint8List());
  return path;
}

/// Drops the files at `paths` on the middle of `over`, as desktop_drop's
/// platform side would.
Future<void> dropFiles(Harness h, Finder over, List<String> paths) async {
  await drag(h, "entered", over);
  await drag(h, "updated", over);
  final call = MethodCall("performOperation", paths);
  await h.tester.binding.defaultBinaryMessenger.handlePlatformMessage(
    "desktop_drop",
    const StandardMethodCodec().encodeMethodCall(call),
    (_) {},
  );
  await h.settle();
}

/// Goes through two incognito chats, each from the menu beside "New chat" to
/// its end. The first moves to a model outside a TEE before any message. The
/// second gets a reply, a call that asks, and a page in the run's private
/// browser.
Future<void> incognitoChats(Tour t) async {
  final h = t.h;
  ChatView? chat() => h.store.chat.value;
  Future<void> ended() => h.untilThat(
    "the turn's end",
    () => chat()?.run == RunView.idle && chat()?.browser == false,
  );

  await startIncognito(t, "Work laptop", shot: "127-incognito-menu");
  await h.shoot("127-incognito-empty");

  // The laptop can use a model outside a TEE. The person confirms the switch
  // before any message, and the chat stays empty.
  await h.tap(find.byTooltip(RegExp("^Model: ")));
  final model = find.text("Bay Pro").hitTestable();
  await h.until(model);
  await h.tap(model);
  await h.until(find.byType(ModelSwitchWarning));
  await h.shoot("127-incognito-model-asked");
  await h.tap(find.widgetWithText(FilledButton, "Switch model"));
  await h.untilGone(find.byType(ModelSwitchWarning));
  await h.until(find.byTooltip("Model: Bay Pro"));
  await h.until(find.byType(IncognitoWelcome).hitTestable());
  await h.shoot("127-incognito-model-confirmed");
  await endOpenIncognito(t);

  // A message and its reply, after which the home titles the chat. The mask
  // is in the header, and on the chat's row.
  final saved = h.store.chats.value.length;
  await startIncognito(t, "Cloud");
  await t.send("A quick one");
  await h.until(t.inChat(t.text("quick answer")));
  await ended();
  await t.hideKeyboard();
  const title = "Going through the notes";
  await h.until(within<ChatHeader>(find.text(title)));
  await h.shoot("127-incognito-reply");
  if (!h.wide) {
    await t.back();
    await h.until(within<ChatTile>(find.byType(IncognitoMask)).hitTestable());
    await h.shoot("127-incognito-row");
    await t.openChat(title);
  }

  // What the mask explains.
  await h.tap(within<ChatHeader>(find.byTooltip(incognitoChat)));
  await h.until(find.widgetWithText(AlertDialog, incognitoChat));
  await h.shoot("127-incognito-explained");
  await h.tap(find.widgetWithText(TextButton, "Close"));
  await h.untilGone(find.byType(AlertDialog));

  // A call that asks, with no answer that lasts.
  await t.send("Look at my notes");
  final allow = find.widgetWithText(FilledButton, "Allow");
  await h.until(allow);
  await t.hideKeyboard();
  await t.reveal(allow);
  expect(find.textContaining("Always allow"), findsNothing);
  await h.shoot("127-incognito-approval");
  await h.tap(allow);
  await h.until(t.inChat(t.text("Saved to")));
  await ended();

  // The run's private browser, offered in the header, and its live view.
  await t.send("Browse the shop");
  final browser = within<ChatHeader>(
    find.bySemanticsLabel("See the agent's browser"),
  );
  await h.until(browser);
  await t.hideKeyboard();
  await h.shoot("127-incognito-browser");
  await h.tap(browser);
  await h.untilThat(
    "the shop's page",
    () => drawn(find.byType(LiveStage)) == 1,
  );
  await h.shoot("127-incognito-live-view");
  await h.tap(within<LiveViewPage>(find.byTooltip("Close")));
  await h.untilGone(find.byType(LiveViewPage));
  await h.tap(t.button("Stop"));
  await ended();

  // Ending it asks first, then the chat is gone.
  await endOpenIncognito(t, shot: "127-incognito-end");
  await h.untilGone(find.text(title));
  expect(find.byType(ChatTile), findsNWidgets(saved));
  expect(find.byType(IncognitoMask), findsNothing);
  await h.shoot("127-incognito-ended");
}

/// Starts an incognito chat on the home named `home`, from the menu beside
/// "New chat", which it shoots as `shot` if given.
Future<void> startIncognito(Tour t, String home, {String? shot}) async {
  final h = t.h;
  await ready(t);
  if (h.store.selectedHome?.name != home) {
    await t.press(t.text("Runs on "));
    await h.tap(
      find.ancestor(
        of: find.textContaining("$home · "),
        matching: find.byType(CheckedPopupMenuItem<String>),
      ),
    );
    await h.untilThat(home, () => h.store.selectedHome?.name == home);
  }
  await t.back();
  final more = find.byType(MoreNewChats).hitTestable();
  await h.until(more);
  await h.tap(more);
  final start = find.text(newIncognitoChat).hitTestable();
  await h.until(start);
  if (shot != null) await h.shoot(shot);
  await h.tap(start);
  await h.until(find.byType(IncognitoWelcome).hitTestable());
}

/// Ends the open incognito chat, the only one, from its header, shooting the
/// question as `shot` if given.
Future<void> endOpenIncognito(Tour t, {String? shot}) async {
  final h = t.h;
  final end = within<ChatHeader>(
    find.byWidgetPredicate(
      (widget) =>
          widget is Text && widget.data == endIncognitoChat ||
          widget is IconButton && widget.tooltip == endIncognitoChat,
    ),
  );
  await h.tap(end);
  await h.until(find.text("End this incognito chat?"));
  if (shot != null) await h.shoot(shot);
  await h.tap(find.widgetWithText(FilledButton, "End chat"));
  await h.untilGone(find.byType(AlertDialog));
  await h.untilThat("the chat gone", () => !h.store.hasIncognito);
  await h.until(find.byType(ChatTile).hitTestable());
}

/// Searches the chats, from their list: an answer's words, the matches
/// marked in its excerpt, then words no chat holds; then clears the field.
Future<void> searchChats(Tour t) async {
  final h = t.h;
  await h.untilThat("the chats", () => h.store.chats.value.length == 3);
  final field = find.descendant(
    of: find.byType(ChatSearchField),
    matching: find.byType(TextField),
  );
  await t.type(field, "pasteis belem");
  await h.until(find.byType(SearchHitTile));
  await h.shoot("51-search");
  await t.type(field, "pasteis tokyo");
  await h.until(find.text("No chats match."));
  await h.shoot("51-search-none");
  await t.type(field, "");
  await h.until(find.byType(ChatTile));
}

/// Opens the desktop of the open chat's cloud home from the chat's header: by
/// its button, labelled or an icon, or from the chat's menu where a small
/// phone's header has no room for the button.
Future<void> openDesktop(Tour t) async {
  final h = t.h;
  await h.untilThat("the chat's cloud home", () {
    final home = h.store.chat.value?.home;
    return home != null && h.store.home(home)?.kind == HomeKind.cloud;
  });
  final actions = within<ChatHeader>(find.byTooltip("Chat actions"));
  await h.until(actions.hitTestable());
  final button = within<ChatHeader>(
    find.byWidgetPredicate(
      (widget) =>
          widget is Text && widget.data == "Desktop" ||
          widget is IconButton && widget.tooltip == "Desktop",
    ),
  );
  if (button.evaluate().isNotEmpty) return h.tap(button);
  await h.tap(actions);
  final item = find.widgetWithText(PopupMenuItem<String>, "Desktop");
  await h.until(item.hitTestable());
  await h.tap(item);
}

/// Exports a chat from its row's menu, which a secondary click opens on a
/// desktop and a long press on a phone, then from the chat's menu: each
/// menu open, then its dialog confirmed with nothing ticked.
Future<void> exportChat(Tour t) async {
  final h = t.h;
  final row = within<ChatTile>(
    find.widgetWithText(ListTile, "Three days in Lisbon"),
  ).hitTestable();
  final export = find
      .widgetWithText(PopupMenuItem<String>, "Export")
      .hitTestable();
  final dialog = find.widgetWithText(AlertDialog, "Export chat");
  final confirm = find
      .descendant(
        of: dialog,
        matching: find.widgetWithText(FilledButton, "Export"),
      )
      .hitTestable();
  final actions = within<ChatHeader>(
    find.byTooltip("Chat actions"),
  ).hitTestable();

  Future<void> confirmExport(String shot) async {
    await h.until(export);
    await h.shoot(shot);
    await h.tap(export);
    await h.until(confirm);
    await h.tap(confirm);
    await h.untilGone(dialog);
  }

  FocusManager.instance.primaryFocus?.unfocus();
  await h.untilThat(
    "the keyboard to close",
    () => h.tester.view.viewInsets.bottom == 0,
  );
  await h.until(row);
  if (isDesktop) {
    await h.tester.tap(row, buttons: kSecondaryButton);
  } else {
    await h.longPress(row);
  }
  await confirmExport("51-export-row-menu");

  await h.until(row);
  await h.tap(row);
  await h.until(actions);
  await h.tap(actions);
  await confirmExport("51-export-chat-menu");
  await h.until(actions);
  expect(find.byType(SnackBar), findsNothing);
  await t.back();
}

/// Waits for the account and its credit, and on a phone opens a new chat:
/// the welcome, or the plan where it can't run without one.
Future<void> ready(Tour t) async {
  await t.h.untilThat(
    "the account",
    () =>
        t.h.store.session.value is ReadySessionView &&
        t.h.store.readCredit != null,
  );
  if (!t.h.wide) await t.h.tap(find.text("New chat"));
  await t.h.until(find.byType(NewChatWelcome));
}

/// Shoots a new chat as `name`, and on a phone the chats first.
Future<void> shootNewChat(Tour t, String name) async {
  final h = t.h;
  await h.untilThat(
    "the account",
    () =>
        h.store.session.value is ReadySessionView && h.store.readCredit != null,
  );
  if (!h.wide) await h.shoot("$name-chats");
  await ready(t);
  await h.shoot(name);
  await t.back();
}

/// Waits for the read even when the Activity disclosure is closed.
Future<void> historyRead(Tour t) => t.h.untilThat(
  "the history",
  () => t.h.store.creditHistory.value?.loading == false,
);

/// Opens the credit page, with its history read.
Future<void> openCredits(Tour t) async {
  await ready(t);
  await t.back();
  await t.openCredits();
  await historyRead(t);
}

/// Shoots the credit page as `name`.
Future<void> shootCredits(Tour t, String name) async {
  await openCredits(t);
  await t.h.shoot(name);
}

/// Opens Credits from the plan action on a blocked new chat.
Future<void> seePlanFromChat(Tour t) async {
  await t.h.tap(within<NewChatWelcome>(find.text("See plan")));
  await t.h.until(find.byType(CreditsPage));
}

/// Closes Credits and waits for the page underneath.
Future<void> closeCredits(Tour t) async {
  await t.h.tap(within<CreditsPage>(t.button("Close")));
  await t.h.untilGone(find.byType(CreditsPage));
}

/// Scrolls the credit page to the first match once it is built.
Future<void> showCredits(Tour t, Finder finder) async {
  final found = within<CreditsPage>(finder);
  await t.h.until(found);
  await t.tester.ensureVisible(found.first);
  await t.tester.pump();
}

/// Opens a closed disclosure on Credits.
Future<void> openCreditDetail(Tour t, String label) async {
  final tile = find.widgetWithText(ListTile, label);
  await showCredits(t, tile);
  await t.h.tap(within<CreditsPage>(tile));
}

/// Shoots the credit page from `label` down, as `name`.
Future<void> shootCreditsFrom(Tour t, String label, String name) async {
  await showCredits(t, find.text(label));
  await t.h.shoot(name);
}

/// Presses the credit page's first button labelled `label`.
Future<void> pressCredits(Tour t, String label) async {
  final button = find.ancestor(
    of: find.text(label),
    matching: find.bySubtype<ButtonStyleButton>(),
  );
  await showCredits(t, button);
  await t.h.tap(within<CreditsPage>(button));
}

/// Turns the plan's renewal on or off, on the credit page.
Future<void> pressSwitch(Tour t) async {
  final toggle = find.byType(Switch);
  await showCredits(t, toggle);
  await t.h.tap(within<CreditsPage>(toggle));
}

/// Picks the row `name` in the credit page's open chooser.
Future<void> pick(Tour t, String name) async {
  final row = find.descendant(
    of: find.byType(RadioGroup<String>),
    matching: find.text(name),
  );
  await showCredits(t, row);
  await t.h.tap(within<CreditsPage>(row));
}

/// Whether the credit page's payment is at the state `S`, for
/// [Harness.holdAt].
bool Function() paymentIs<S extends PaymentState>(Tour t) =>
    () => t.h.store.credits.value?.payment?.state is S;

/// Starts the plan by card from the credit page: "Opening Stripe…", then
/// Stripe's page, which opens itself, shot as `starting` and `ready` if given.
Future<void> checkout(Tour t, {String? starting, String? ready}) async {
  final h = t.h;
  await openCredits(t);
  await pressCredits(t, "Start plan");
  await h.holdAt(
    "the payment starting",
    paymentIs<StartingPaymentState>(t),
    act: () => pressCredits(t, "Continue to Stripe"),
    then: () async {
      await h.until(find.text("Opening Stripe…"));
      if (starting != null) await h.shoot(starting);
    },
  );
  await h.holdAt(
    "Stripe's page",
    paymentIs<ReadyPaymentState>(t),
    then: () async {
      await showCredits(t, find.text("Continue on Stripe"));
      if (ready != null) await h.shoot(ready);
      expect(h.launcher.opened, [startsWith("https://checkout.invalid/pay/")]);
    },
  );
}

/// Presses the credit page's button labelled `label`, which charges a wallet,
/// and shoots the charge under way as `name`.
Future<void> shootCharging(Tour t, String label, String name) => t.h.holdAt(
  "the wallet being charged",
  paymentIs<ChargingPaymentState>(t),
  act: () => pressCredits(t, label),
  then: () => shootCreditsFrom(t, "Charging your wallet…", name),
);

/// Opens Settings at "While you're away", with the lines under it.
Future<void> whileAway(Tour t) async {
  await ready(t);
  await t.back();
  await t.openSettings();
  await t.openSetting("What this device checked");
  await t.scrollSettingsTo(find.text("While you're away"));
}

/// Opens the home in Settings and waits for its detail to say `line`.
Future<void> homesWith(Tour t, String line, {String home = "Cloud"}) async {
  await ready(t);
  await t.back();
  await t.openSettings();
  await t.openSetting(home);
  await t.scrollSettingsTo(t.text(line));
}

/// Shoots, as `name`, the empty chat and the homes, then Settings' homes once
/// one says `line`: of a cloud home whose computer was deleted, or is new.
Future<void> shootComputer(Tour t, String name, String line) async {
  final h = t.h;
  await ready(t);
  await h.shoot("$name-chat");
  // A phone lists the homes on the chats page, not beside the new chat.
  if (!h.wide) {
    await t.back();
    await h.shoot("$name-homes");
  }
  await homesWith(t, line);
  await h.shoot("$name-settings");
}

/// Shoots, as `name`, the new chat, and on a phone the homes, once the cloud
/// home's disk is measured, and returns it.
Future<DiskView> shootDisk(Tour t, String name) async {
  final h = t.h;
  DiskView? disk() => h.home(HomeKind.cloud)?.disk;
  await ready(t);
  await h.untilThat("the disk", () => disk() != null);
  await h.shoot("$name-chat");
  await t.back();
  if (!h.wide) await h.shoot("$name-homes");
  return disk()!;
}

/// Shoots, as `name`, the home list once the laptop's update is ready, then
/// Settings at its card.
Future<void> shootUpdate(Tour t, String name) async {
  final h = t.h;
  await ready(t);
  // A phone lists the homes on the chats page, not beside the new chat.
  await t.back();
  await h.until(within<HomeLine>(find.text("Update ready")));
  await h.shoot("$name-homes");
  await t.openSettings();
  await t.openSetting("Work laptop");
  await t.scrollSettingsTo(find.text("Restart to update"));
  await h.shoot("$name-settings");
}

/// Shoots, as `name`, the payment methods once a wallet's row says `line`.
Future<void> shootWallet(Tour t, String name, String line) async {
  await openCredits(t);
  await openCreditDetail(t, "Payment methods");
  await showCredits(t, t.text(line));
  await t.h.shoot(name);
}

/// Connects a wallet by Lexe, and shoots, as `name`, how the flow ended
/// once it says `line`.
Future<void> shootConnect(Tour t, String name, String line) async {
  await openCredits(t);
  await openCreditDetail(t, "Payment methods");
  await pressCredits(t, "Add a payment method");
  await pressCredits(t, "Lexe");
  await showCredits(t, t.text(line));
  await t.h.shoot(name);
}

/// Asks for a Lightning invoice for the suggested extra credits, and shows
/// it, shot as `shot` if given.
Future<void> payInvoice(Tour t, {String? shot}) async {
  await openCredits(t);
  await pressCredits(t, "Buy extra credits");
  await pick(t, "Pay an invoice");
  await t.h.holdAt(
    "the invoice",
    paymentIs<InvoicePaymentState>(t),
    act: () => pressCredits(t, "Show the invoice"),
    then: () async {
      await t.h.until(find.text("Copy invoice"));
      await showCredits(
        t,
        find.text("Pay this invoice from any Lightning wallet."),
      );
      if (shot != null) await t.h.shoot(shot);
    },
  );
}

/// Opens Settings, and the dialog that removes the machine home.
Future<void> openRemoval(Tour t) async {
  await t.openSettings();
  await t.openSetting("Work laptop");
  await t.scrollSettingsTo(find.text("Remove this home"));
  await t.h.tap(find.text("Remove this home"));
  await t.h.until(find.text("Remove Work laptop?"));
}

/// Types the machine home's name to confirm, and removes it unless not to.
Future<void> confirmRemoval(Tour t, {bool remove = true}) async {
  await t.type(t.field("Type the home's name to confirm"), "Work laptop");
  await t.hideKeyboard();
  if (remove) await t.h.tap(find.widgetWithText(FilledButton, "Remove"));
}

/// Types `password` into the confirm screen, and deletes the account.
Future<void> deleteAccount(Tour t, String password) async {
  await t.type(within<AlertDialog>(find.byType(TextField)), password);
  await t.hideKeyboard();
  await t.h.tap(find.widgetWithText(FilledButton, "Delete account"));
}

/// Types `password` into the email's removal, and removes it.
Future<void> removeEmail(Tour t, String password) async {
  await t.type(within<AlertDialog>(find.byType(TextField)), password);
  await t.hideKeyboard();
  await t.h.tap(find.widgetWithText(FilledButton, "Remove email"));
}

/// Shoots Cloud's connections or the selected account in Settings, runs
/// `then` there if given, and returns to a new chat.
Future<void> shootConnections(
  Tour t,
  String name, {
  String? account,
  Future<void> Function()? then,
}) async {
  final h = t.h;
  await t.back();
  await t.openSettings();
  if (account == null) {
    await t.openSetting("Cloud");
    final connections = find.widgetWithText(InkWell, "Connections");
    await t.scrollSettingsTo(connections);
    await h.tap(connections);
    await h.until(find.text("Connections on Cloud"));
  } else {
    await t.openSetting(account);
    await h.until(find.text("On Cloud"));
  }
  await h.shoot(name);
  await then?.call();
  await t.closeSettings();
  if (!h.wide) await h.tap(find.text("New chat"));
}

/// Sends `message` in the new chat, and waits for the offer's card, whose
/// title is `title`.
Future<void> offer(Tour t, String message, String title) async {
  await t.send(message);
  await t.h.until(find.text(title));
  await t.reveal(find.text(title));
}

/// `finder`, within the page of type `T` only.
Finder within<T>(Finder finder) =>
    find.descendant(of: find.byType(T), matching: finder);

/// Adds a routine on the selected home, from the routines.
Future<void> addRoutine(Tour t) async {
  final add = find.text("New routine").last;
  await t.h.until(add);
  await t.scrollSettingsTo(add);
  await t.h.tap(add);
  await t.type(
    t.field("Message to the agent"),
    "Water "
    "the "
    "plants",
  );
  await t.hideKeyboard();
  await t.h.tap(find.widgetWithText(FilledButton, "Add routine"));
  await t.h.until(find.text("Water the plants"));
}

/// Fills the sign-up form, with `email` if given, and sends it by `button`.
Future<void> signUp(Tour t, {String? email, required String button}) async {
  if (email != null) await t.type(t.field("Email"), email);
  await t.type(t.field("Password"), password);
  await t.type(t.field("Confirm password"), password);
  await t.h.until(find.text("Strong password"));
  await t.press(find.text(button));
}

/// Enters the fake's mailed code, and sends it by `button`.
Future<void> enterCode(Tour t, String button) async {
  await t.h.until(t.field("Code"));
  await t.type(t.field("Code"), "1234-5678");
  await t.press(find.widgetWithText(FilledButton, button));
}

/// Sends a code to new@example.com from the email's open form.
Future<void> sendEmailCode(Tour t) async {
  await t.type(t.field("Email"), "new@example.com");
  await t.press(find.widgetWithText(FilledButton, "Send code"));
  await t.h.until(
    find.text(
      "Enter the code we sent to new@example.com. The code works for 10 "
      "minutes.",
    ),
  );
}

/// Confirms the email's code with the password, pressing `button`, back at
/// the email.
Future<void> confirmEmail(Tour t, String button) async {
  await t.type(t.field("Code"), "1234-5678");
  await t.type(t.field("Password"), "correct horse");
  await t.press(find.widgetWithText(FilledButton, button));
  await t.h.untilGone(t.field("Code"));
}

/// Opens Settings at the account's email.
Future<void> openEmail(Tour t) async {
  await ready(t);
  await t.back();
  await t.openSettings();
  await t.openSetting("Email");
}
