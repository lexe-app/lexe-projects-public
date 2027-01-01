import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/app_store.dart' show FakeAppStore;
import 'package:lexe_bot/apple.dart' show ApplePurchases;
import 'package:lexe_bot/credits_simple.dart' show refillLine;
import 'package:lexe_bot/date_format.dart' show formatDay, formatDayAndTime;
import 'package:lexe_bot/route/chat.dart' show ChatPane, NewChatWelcome;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/credit_status.dart'
    show CreditLimit, CreditStatus;
import 'package:lexe_bot/widget/opening.dart' show OpeningMessage;
import 'package:lexe_bot/widget/payment.dart' show CreditButton;
import 'package:lexe_bot/widget/plan.dart' show PlanPanel;

import 'apple_test.dart' show appleOffer, openApple, planProduct;
import 'composer_test.dart' show models;
import 'credit_views.dart' show activePlan, creditsView;
import 'credits_simple_test.dart' show creditSummary;
import 'fake.dart' show drawUntil, startFake, untilShown;
import 'fixtures.dart' show TestStore, cloudIn, userBlock;
import 'phone_width_test.dart' show phone;
import 'readable_text.dart' show expectReadableText;
import 'storefront_test.dart' show inStore;
import 'welcome_test.dart' show openingIn;

final now = DateTime.now();
final tomorrow = DateTime(now.year, now.month, now.day + 1, 16);
final refillAt = tomorrow.millisecondsSinceEpoch ~/ 1000;

const spentNotice =
    "Your cloud computer is out of credits. Chat can continue without it.";

/// A summary that allows chat while Cloud's computer is out of credits.
rs.CreditsView spentComputer(rs.CreditsAction action) => creditsView(
  null,
  summary: creditSummary(computerSpent: true, action: action),
);

Future<void> show(
  WidgetTester tester,
  TestStore t, {
  bool credits = false,
  ThemeData? theme,
}) => tester.pumpWidget(
  MaterialApp(
    theme: theme ?? LxTheme.light(),
    home: credits
        ? CreditsPage(store: t.store)
        : Scaffold(body: ChatPane(store: t.store)),
  ),
);

void main() {
  const see = rs.CreditsAction.seePlan;
  const buy = rs.CreditsAction.buyCredits;
  const review = rs.CreditsAction.reviewPayment;
  const add = rs.CreditsAction.addEmail;
  const none = rs.CreditsAction.none;
  for (final theme in [LxTheme.light(), LxTheme.dark()]) {
    testWidgets(
      "credit breakdown is readable in ${theme.brightness}",
      (tester) async {
        await phone(tester, size: const Size(390, 844));
        final t = TestStore()..signIn();
        t.store.credits.value = creditsView(
          null,
          summary: creditSummary(
            plan: rs.RenewsCreditsPlan(at: refillAt),
            saved: 12345,
          ),
        );
        await show(tester, t, credits: true, theme: theme);
        await tester.tap(find.text("Credit breakdown"));
        await tester.pumpAndSettle();
        for (final line in [
          "3,000 weekly credits left",
          "12,345 credits saved",
        ]) {
          expect(find.textContaining(line), findsOne);
        }
        expectReadableText(tester);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );
    testWidgets(
      "credit warnings are readable in ${theme.brightness}",
      (tester) async {
        await phone(tester, size: const Size(390, 844));
        final t = TestStore()..signIn();
        t.store.credits.value = creditsView(
          null,
          summary: creditSummary(
            left: 8,
            standing: const rs.LowCreditsStanding(),
            plan: rs.PaymentDueCreditsPlan(
              since: refillAt,
              graceUntil: refillAt,
              paused: false,
              failedPrice: r"$25",
            ),
          ),
        );
        await show(tester, t, theme: theme);
        final low = find.textContaining("Only 8 credits left");
        expect(low, findsOne);
        expectReadableText(tester);

        await tester.tap(low);
        await tester.pumpAndSettle();
        for (final line in [r"Your $25 payment failed.", "Chat works until"]) {
          expect(find.textContaining(line), findsOne);
        }
        expectReadableText(tester);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );
  }
  for (final (why, reason, action, label) in const [
    (
      rs.WhyOut.daySpent,
      "Out of credits. Today's credits are used up.",
      see,
      "See plan",
    ),
    (
      rs.WhyOut.usedUp,
      "Out of credits. This week's credits are used up.",
      buy,
      "Buy credits",
    ),
    (
      rs.WhyOut.belowZero,
      "Your balance is 420 credits below zero.",
      buy,
      "Buy credits",
    ),
    (rs.WhyOut.noPlan, "You need a plan to start a chat.", see, "See plan"),
    (
      rs.WhyOut.door,
      "Add an email address to get 100 free credits each day.",
      add,
      "Add email",
    ),
    (
      rs.WhyOut.signIn,
      "Your free credits were paused while you were away.",
      none,
      null,
    ),
    (
      rs.WhyOut.computerSpent,
      "Your cloud computer is out of credits.",
      see,
      "See plan",
    ),
    (
      rs.WhyOut.lapsed,
      "Your plan is paused because payment is due.",
      review,
      "Review payment",
    ),
    (rs.WhyOut.ended, "Your plan has ended.", see, "See plan"),
    (
      rs.WhyOut.broken,
      "Your plan has ended and your cloud computer is gone.",
      see,
      "See plan",
    ),
    (
      rs.WhyOut.retrying,
      "Your plan is paused while Apple retries your payment.",
      review,
      "Review payment",
    ),
    (
      rs.WhyOut.unknown,
      "Chat is unavailable because of a credit or plan problem.",
      none,
      null,
    ),
  ]) {
    testWidgets(
      "a blocked composer says why and fills its action for ${why.name}",
      (tester) async {
        await phone(tester, size: const Size(390, 844));
        final summary = creditSummary(
          standing: rs.OutCreditsStanding(why: why),
          left: 0,
          owed: why == rs.WhyOut.belowZero ? 420 : 0,
          action: action,
          plan: why == rs.WhyOut.lapsed
              ? rs.PaymentDueCreditsPlan(
                  since: refillAt,
                  graceUntil: refillAt,
                  paused: true,
                )
              : const rs.FreeCreditsPlan(),
        );
        final t = TestStore()..signIn();
        t.store.credits.value = creditsView(why, summary: summary);
        await show(tester, t);
        final limit = find.byType(CreditLimit);
        expect(
          find.descendant(of: limit, matching: find.text(reason)),
          findsOne,
        );
        expect(find.byType(Composer), findsNothing);
        final actions = find.descendant(
          of: limit,
          matching: find.byType(CreditButton),
        );
        expect(
          tester
              .widgetList<CreditButton>(actions)
              .map((button) => button.label),
          [?label],
        );
        if (label != null) {
          expect(find.widgetWithText(FilledButton, label), findsOne);
        }
      },
    );
  }

  testWidgets("a spent cloud computer still allows composing on a machine", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.store.credits.value = creditsView(
      rs.WhyOut.computerSpent,
      summary: creditSummary(
        standing: const rs.OutCreditsStanding(why: rs.WhyOut.computerSpent),
      ),
    );
    t.apply(
      rs.HomesUpdate(
        homes: cloudIn(const rs.AsleepHomeState(), selected: "laptop"),
      ),
    );
    await show(tester, t);
    expect(find.byType(CreditLimit), findsNothing);
    expect(find.byType(Composer), findsOne);
  });

  testWidgets(
    "the welcome home chooser takes a tap at its lower edge",
    (tester) async {
      await phone(tester, size: const Size(390, 844));
      final t = TestStore()..signIn();
      t.store.credits.value = spentComputer(see);
      await show(tester, t);
      final chooser = find.byTooltip("Where new chats run");
      final rect = tester.getRect(chooser);
      expect(rect.height, greaterThanOrEqualTo(44));
      await tester.tapAt(Offset(rect.center.dx, rect.bottom - 1));
      await tester.pumpAndSettle();
      expect(find.byType(CheckedPopupMenuItem<String>), findsWidgets);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
    }),
  );

  testWidgets("Cloud announces its spent computer while chat can continue", (
    tester,
  ) async {
    await phone(tester, size: const Size(390, 844));
    final t = TestStore()
      ..signIn()
      ..openChat([userBlock("u1", "Hi")]);
    t.store.credits.value = spentComputer(see);
    await show(tester, t);
    final line = find.text(spentNotice);
    final plan = find.widgetWithText(OutlinedButton, "See plan");
    final semantics = tester.ensureSemantics();
    expect(
      tester.getSemantics(find.bySemanticsLabel(spentNotice)),
      matchesSemantics(
        label: spentNotice,
        isLiveRegion: true,
        textDirection: TextDirection.ltr,
      ),
    );
    semantics.dispose();
    expect(
      tester.getBottomLeft(line).dy,
      lessThan(tester.getTopLeft(find.byType(CreditStatus)).dy),
    );
    expect(find.byType(Composer), findsOne);
    await tester.tap(plan);
    await tester.pumpAndSettle();
    final credits = find.byType(CreditsPage);
    expect(find.descendant(of: credits, matching: line), findsOne);
    Navigator.of(tester.element(credits)).pop();
    await tester.pumpAndSettle();

    t.store.credits.value = spentComputer(none);
    await tester.pump();
    expect(line, findsOne);
    expect(plan, findsNothing);
    t.apply(
      rs.HomesUpdate(
        homes: cloudIn(
          rs.NoComputerHomeState(
            deletedAt: refillAt,
            next: rs.NextComputer.whenUsed,
          ),
        ),
      ),
    );
    await tester.pump();
    expect(line, findsNothing);
    expect(find.byType(Composer), findsOne);
  });

  testWidgets(
    "a new Cloud chat puts its spent notice and action in the lead",
    (tester) async {
      await phone(tester, size: const Size(320, 640));
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final t = TestStore()..signIn();
      t.store.credits.value = spentComputer(see);
      await show(tester, t);

      final welcome = find.byType(NewChatWelcome);
      final line = find.text(spentNotice);
      final plan = find.widgetWithText(OutlinedButton, "See plan");
      final usualLead = find.text(
        "Ask about anything. Only you can read your chats and files.",
      );
      expect(line, findsOne);
      expect(find.descendant(of: welcome, matching: line), findsOne);
      expect(usualLead, findsNothing);
      expect(find.byType(Composer), findsOne);
      expect(tester.widget<Text>(line).textAlign, TextAlign.center);
      expect(
        tester.getTopLeft(plan).dy,
        greaterThan(tester.getBottomLeft(line).dy),
      );
      expect(tester.getCenter(plan).dx, closeTo(160, 0.1));
      await tester.ensureVisible(plan);
      await tester.tap(plan);
      await tester.pumpAndSettle();
      final credits = find.byType(CreditsPage);
      expect(tester.widget<CreditsPage>(credits).action, see);
      Navigator.of(tester.element(credits)).pop();
      await tester.pumpAndSettle();

      for (final action in rs.CreditsAction.values.where((a) => a != see)) {
        t.store.credits.value = spentComputer(action);
        await tester.pump();
        expect(line, findsOne);
        expect(plan, findsNothing);
      }

      t.store.credits.value = spentComputer(see);
      t.apply(
        rs.HomesUpdate(
          homes: cloudIn(
            rs.NoComputerHomeState(
              deletedAt: refillAt,
              next: rs.NextComputer.whenUsed,
            ),
          ),
        ),
      );
      await tester.pump();
      final deleted = find.textContaining("Cloud's computer was deleted on");
      expect(deleted, findsOne);
      expect(line, findsNothing);
      expect(plan, findsNothing);

      t.apply(
        rs.HomesUpdate(
          homes: cloudIn(const rs.AsleepHomeState(), selected: "laptop"),
        ),
      );
      await tester.pump();
      expect(deleted, findsNothing);
      expect(line, findsNothing);
      expect(plan, findsNothing);
      expect(
        find.textContaining("the folders that Work laptop shares"),
        findsOne,
      );
      expect(tester.takeException(), isNull);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets(
    "a new Cloud chat with an opening aligns the spent notice to the left",
    (tester) async {
      await phone(tester, size: const Size(320, 640));
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final t = TestStore()..signIn();
      t.store.credits.value = spentComputer(see);
      t.apply(rs.HomesUpdate(homes: openingIn()));
      await show(tester, t);

      final opening = find.byType(OpeningMessage);
      final line = find.text(spentNotice);
      final plan = find.widgetWithText(OutlinedButton, "See plan");
      expect(line, findsOne);
      expect(tester.widget<Text>(line).textAlign, TextAlign.start);
      final lead = tester.getTopLeft(line);
      expect(lead.dy, greaterThan(tester.getBottomLeft(opening).dy));
      expect(lead.dx, tester.getTopLeft(opening).dx);
      expect(tester.getTopLeft(plan).dx, lead.dx);
      expect(
        tester.getTopLeft(plan).dy,
        greaterThan(tester.getBottomLeft(line).dy),
      );
      expect(tester.takeException(), isNull);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets("a blocked composer can still stop the current reply", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.store.credits.value = creditsView(
      rs.WhyOut.usedUp,
      summary: creditSummary(
        standing: const rs.OutCreditsStanding(why: rs.WhyOut.usedUp),
        action: buy,
      ),
    );
    t.apply(
      const rs.ChatUpdate(
        chat: rs.ChatView(
          id: "a",
          home: "cloud",
          title: "Test",
          run: rs.RunView.thinking,
          modelQuiet: false,
          pending: false,
          held: false,
          browser: false,
        ),
      ),
    );
    await show(tester, t);
    final stop = find.widgetWithText(CreditButton, "Stop");
    expect(stop, findsOne);
    await tester.tap(stop);
    expect(t.dispatched, contains(const rs.StopIntent(chat: "a")));
  });

  final date = formatDay(refillAt * 1000);
  for (final (plan, lines) in [
    (rs.RenewsCreditsPlan(at: refillAt), ["Renews on $date."]),
    (
      rs.EndsCreditsPlan(at: refillAt, filesAt: refillAt),
      [
        "Ends on $date.",
        "Cloud files may be deleted from $date. Your chats stay.",
      ],
    ),
    (rs.ComplimentaryCreditsPlan(until: refillAt), ["Free until $date."]),
    (
      rs.PaymentDueCreditsPlan(
        since: refillAt,
        graceUntil: refillAt,
        paused: false,
        failedPrice: r"$25",
      ),
      [
        r"Your $25 payment failed.",
        "Chat works until ${formatDayAndTime(refillAt * 1000)}.",
      ],
    ),
    (
      rs.PaymentDueCreditsPlan(
        since: refillAt,
        graceUntil: refillAt,
        paused: true,
      ),
      ["Your plan payment is due.", "Paused since $date."],
    ),
    (
      rs.AppleRetryingCreditsPlan(since: refillAt),
      ["Apple has been retrying your payment since $date."],
    ),
    (rs.EndedCreditsPlan(at: refillAt), ["Ended on $date."]),
    (const rs.UnknownCreditsPlan(), ["The plan status is unavailable."]),
  ]) {
    testWidgets("Credits shows ${lines.first}", (tester) async {
      final t = TestStore()..signIn();
      final summary = creditSummary(
        plan: plan,
        left: 3000,
        saved: 17,
        action:
            plan is rs.PaymentDueCreditsPlan ||
                plan is rs.AppleRetryingCreditsPlan
            ? review
            : none,
      );
      t.store.credits.value = creditsView(null, summary: summary);
      await show(tester, t, credits: true);
      expect(find.text("3,000 credits left"), findsOne);
      for (final line in lines) {
        expect(find.text(line), findsOne);
      }
      expect(find.byType(PlanPanel), findsNothing);
      final breakdown = find.text("Credit breakdown");
      await tester.ensureVisible(breakdown);
      await tester.tap(breakdown);
      await tester.pump();
      expect(find.textContaining("17 credits saved"), findsOne);
    });
  }

  testWidgets(
    "keeps the amount above a long draft at the largest text size",
    (tester) async {
      await phone(tester, size: const Size(402, 874));
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final t = TestStore()..signIn();
      t.apply(const rs.ModelsUpdate(models: models));
      t.openChat([userBlock("u", "A garden plan")]);
      t.store.credits.value = creditsView(
        null,
        summary: creditSummary(
          left: 15345,
          refill: rs.WeeklyCreditsRefill(at: refillAt),
        ),
      );
      await show(tester, t);
      final field = find.byType(TextField);
      await tester.enterText(
        field,
        "Could we add a path through the garden and look for plants " * 4,
      );
      await tester.pumpAndSettle();
      const amount = "15,345 credits left";
      final balance = find.textContaining(amount, findRichText: true);
      final composerScroll = find
          .descendant(
            of: find.byType(CreditStatus),
            matching: find.byType(SingleChildScrollView),
          )
          .first;
      for (final inset in [0.0, 318.0]) {
        tester.view.viewInsets = FakeViewPadding(bottom: inset);
        await tester.pumpAndSettle();
        final paragraph = tester.renderObject<RenderParagraph>(balance);
        final shown = paragraph.text.toPlainText(includeSemanticsLabels: false);
        final boxes = paragraph.getBoxesForSelection(
          const TextSelection(baseOffset: 0, extentOffset: amount.length),
        );
        expect(boxes, isNotEmpty);
        for (final box in boxes) {
          final at = paragraph.localToGlobal(box.toRect().center);
          expect(at.dy, greaterThan(tester.getTopLeft(balance).dy));
          expect(at.dy, lessThan(tester.getTopLeft(composerScroll).dy));
        }
        expect(balance.hitTestable(), findsOne);
        expect(shown, startsWith(amount));
        if (inset > 0) expect(shown, amount);
        expect(tester.takeException(), isNull);
      }
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
    }),
  );

  testWidgets(
    "keeps Credits whole in the Chats footer at the largest text size",
    (tester) async {
      await phone(tester, size: const Size(402, 874));
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final t = TestStore()..signIn();
      t.store.credits.value = creditsView(null, summary: creditSummary());
      await tester.pumpWidget(LexeBotApp(store: t.store));
      await tester.pumpAndSettle();
      final link = find.widgetWithText(TextButton, "Credits");
      final paragraph = tester.renderObject<RenderParagraph>(
        find.text("Credits"),
      );
      final lines = paragraph.getBoxesForSelection(
        const TextSelection(baseOffset: 0, extentOffset: 7),
      );
      expect(lines, hasLength(1));
      expect(link.hitTestable(), findsOne);
      await tester.tap(link);
      await tester.pumpAndSettle();
      expect(find.byType(CreditsPage), findsOne);
      expect(tester.takeException(), isNull);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
    }),
  );

  testWidgets(
    "uses the localized App Store plan price in the overview",
    (tester) async {
      await openApple(
        tester,
        creditsView(
          null,
          summary: creditSummary(
            planPrice: const rs.AppStoreCreditsPlanPrice(product: planProduct),
            action: see,
          ),
          offer: appleOffer,
        ),
      );
      expect(find.text(r"$29.99 a month"), findsOne);
      expect(find.textContaining(r"$25"), findsNothing);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets(
    "shows the card plan price during grace on iOS",
    (tester) async {
      await phone(tester, size: const Size(390, 844));
      await openApple(
        tester,
        creditsView(
          null,
          summary: creditSummary(
            plan: rs.PaymentDueCreditsPlan(
              since: refillAt,
              graceUntil: refillAt,
              paused: false,
              failedPrice: r"$25",
            ),
          ),
          offer: appleOffer,
        ),
      );
      expect(find.text(r"$25 a month"), findsOne);
      expect(find.text(r"Your $25 payment failed."), findsOne);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  for (final (scenario, iosPrice, androidPrice) in const [
    ("plan_due_card", r"$25", r"$25"),
    ("plan_apple", r"$29.99", null),
    ("plan_apple_retrying", r"$29.99", null),
  ]) {
    testWidgets(
      "agrees on the held plan price in $scenario",
      (tester) async {
        await phone(tester, size: const Size(390, 844));
        final sellsApple = defaultTargetPlatform == TargetPlatform.iOS;
        final store = startFake(
          scenario,
          pays: sellsApple ? rs.Pays.throughApple : rs.Pays.elsewhere,
        );
        if (sellsApple) {
          inStore(tester, "USA");
          ApplePurchases(store, FakeAppStore());
        }
        await drawUntil(tester, () => store.credits.value?.summary != null);
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: CreditsPage(store: store),
          ),
        );
        final price = sellsApple ? iosPrice : androidPrice;
        if (price != null) {
          await untilShown(tester, find.text("$price a month"));
        }
        final manage = find.text("Manage plan");
        await tester.ensureVisible(manage);
        await tester.tap(manage);
        final terms = price == null
            ? "The plan includes 5,000 weekly credits."
            : "The plan is $price a month, and includes 5,000 weekly credits.";
        await untilShown(tester, find.text(terms));
        if (price == null) {
          expect(find.textContaining("a month"), findsNothing);
        } else {
          final other = price == r"$25" ? r"$29.99" : r"$25";
          expect(find.textContaining("$other a month"), findsNothing);
        }
        if (scenario == "plan_due_card") {
          expect(find.text(r"Your $25 payment failed."), findsOne);
        }
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.iOS,
        TargetPlatform.android,
      }),
    );
  }

  for (final (device, scenario, price, label, restartHint) in const [
    (
      TargetPlatform.iOS,
      "plan_lapsed",
      r"$29.99",
      "Restart the plan",
      r"$29.99 pays for the plan from today.",
    ),
    (
      TargetPlatform.android,
      "plan_apple_ended",
      r"$25",
      "Restart the plan",
      r"$25 pays for the plan from today until ",
    ),
    (TargetPlatform.iOS, "computer_deleted", r"$29.99", "Subscribe", null),
    (
      TargetPlatform.android,
      "computer_deleted_apple",
      r"$25",
      "Start the plan",
      null,
    ),
  ]) {
    testWidgets(
      "agrees on the new purchase price in $scenario on $device",
      (tester) async {
        await phone(tester, size: const Size(390, 844));
        final sellsApple = device == TargetPlatform.iOS;
        final store = startFake(
          scenario,
          pays: sellsApple ? rs.Pays.throughApple : rs.Pays.here,
        );
        if (sellsApple) {
          inStore(tester, "USA");
          ApplePurchases(store, FakeAppStore());
        }
        await drawUntil(tester, () => store.credits.value?.summary != null);
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: CreditsPage(store: store),
          ),
        );
        await untilShown(tester, find.text("$price a month"));
        final manage = find.text("Manage plan");
        await tester.ensureVisible(manage);
        await tester.tap(manage);
        final start = find.text(label);
        await untilShown(tester, start);
        if (restartHint == null) {
          await untilShown(
            tester,
            find.descendant(
              of: find.byType(PlanPanel),
              matching: find.text("$price a month", findRichText: true),
            ),
          );
        }
        if (!sellsApple) {
          await tester.ensureVisible(start);
          await tester.tap(start);
          final wallet = find.text("Alby Hub");
          await untilShown(tester, wallet);
          await tester.ensureVisible(wallet);
          await tester.tap(wallet);
          await untilShown(tester, find.text("Pay $price with Alby Hub"));
        }
        if (restartHint != null) {
          await untilShown(tester, find.textContaining(restartHint));
        }
      },
      variant: TargetPlatformVariant.only(device),
    );
  }

  testWidgets("aligns a plan price at the edge, then under the label", (
    tester,
  ) async {
    await phone(tester, size: const Size(390, 844));
    final t = TestStore()..signIn();
    t.store.credits.value = creditsView(
      null,
      summary: creditSummary(plan: rs.RenewsCreditsPlan(at: refillAt)),
    );
    await show(tester, t, credits: true);
    final label = find.text("Plan");
    final price = find.text(r"$25 a month");
    final row = find.ancestor(of: price, matching: find.byType(OverflowBar));
    expect(tester.getTopLeft(price).dy, tester.getTopLeft(label).dy);
    expect(tester.getTopRight(price).dx, tester.getTopRight(row).dx);

    tester.view.physicalSize = const Size(320, 844);
    tester.platformDispatcher.textScaleFactorTestValue = 3.12;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(price).dy,
      greaterThan(tester.getTopLeft(label).dy),
    );
    expect(tester.getTopLeft(price).dx, tester.getTopLeft(label).dx);
  });

  testWidgets(
    "omits a plan price the app cannot display",
    (tester) async {
      await phone(tester, size: const Size(390, 844));
      final t = TestStore()..signIn();
      t.store.credits.value = creditsView(
        null,
        summary: creditSummary(
          plan: rs.RenewsCreditsPlan(at: refillAt),
          planPrice: null,
        ),
      );
      await show(tester, t, credits: true);
      expect(find.text("Plan"), findsOne);
      expect(find.textContaining("a month"), findsNothing);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );

  for (final (size, scale, platform) in const [
    (Size(320, 640), 1.0, TargetPlatform.iOS),
    (Size(320, 640), 1.0, TargetPlatform.android),
    (Size(320, 640), 3.12, TargetPlatform.iOS),
    (Size(320, 640), 3.12, TargetPlatform.android),
    (Size(1190, 800), 1.0, TargetPlatform.macOS),
  ]) {
    testWidgets(
      "credit status and overview fit $size, $scale on $platform",
      (tester) async {
        await phone(tester, size: size);
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final semantics = tester.ensureSemantics();
        final summary = creditSummary(
          left: 8,
          standing: const rs.LowCreditsStanding(),
          refill: rs.DailyCreditsRefill(at: refillAt, credits: 100),
          action: see,
        );
        final t = TestStore()..signIn();
        t.store.credits.value = creditsView(null, summary: summary);
        await show(tester, t);
        final refill = refillLine(summary)!;
        final status = find.textContaining(
          "Only 8 credits left",
          findRichText: true,
        );
        final button = find.ancestor(
          of: status,
          matching: find.byType(TextButton),
        );
        if (platform != TargetPlatform.macOS) {
          expect(tester.getSize(button).height, greaterThanOrEqualTo(44));
        }
        expect(
          find.bySemanticsLabel(
            "Only 8 credits left, back${refill.substring(4)}.",
          ),
          findsOne,
        );
        semantics.dispose();
        await tester.ensureVisible(button);
        await tester.tap(button);
        await tester.pumpAndSettle();
        expect(find.text("Only 8 credits left"), findsOne);
        expect(find.text(refill), findsOne);
        final start = find.widgetWithText(FilledButton, "Start plan");
        await tester.scrollUntilVisible(
          start,
          100,
          scrollable: find.descendant(
            of: find.byType(CreditsPage),
            matching: find.byType(Scrollable),
          ),
        );
        await tester.pump();
        expect(start.hitTestable(), findsOne);
        expect(find.byType(PlanPanel), findsNothing);
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(platform),
    );
  }

  testWidgets(
    "the paid overview opens the existing amount and payment form",
    (tester) async {
      await phone(tester, size: const Size(390, 844));
      final t = TestStore()..signIn();
      final summary = creditSummary(
        plan: rs.RenewsCreditsPlan(at: refillAt),
        action: buy,
      );
      t.store.credits.value = creditsView(
        null,
        summary: summary,
        plan: activePlan(refillAt),
      );
      await show(tester, t, credits: true);
      final buyButton = find.widgetWithText(FilledButton, "Buy credits");
      expect(buyButton, findsOne);
      await tester.tap(buyButton);
      await tester.pump();
      expect(find.widgetWithText(TextField, "Amount"), findsOne);
      expect(find.text("Pay with"), findsOne);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );
}
