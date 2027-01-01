import 'dart:ui' show BoxHeightStyle;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart'
    show FontLoader, LogicalKeyboardKey, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/app_store.dart' show FakeAppStore;
import 'package:lexe_bot/apple.dart' show ApplePurchases;
import 'package:lexe_bot/credits_simple.dart' show refillLine;
import 'package:lexe_bot/date_format.dart'
    show formatDay, formatDayAndTime, formatTime;
import 'package:lexe_bot/route/chat.dart'
    show ChatHeader, ChatPane, NewChatWelcome;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/style.dart' show LxPalette, LxTheme, Space;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/components.dart' show LxLogo;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/credit_status.dart'
    show CreditLimit, CreditStatus;
import 'package:lexe_bot/widget/opening.dart' show OpeningMessage;
import 'package:lexe_bot/widget/payment.dart' show CreditButton;
import 'package:lexe_bot/widget/plan.dart' show PlanPanel;

import 'apple_test.dart' show appleOffer, openApple, planProduct;
import 'composer_test.dart' show models, settingsNaming;
import 'connections_test.dart' show offerBlock;
import 'credit_views.dart' show activePlan, creditsView;
import 'credits_simple_test.dart' show creditSummary;
import 'fake.dart' show drawUntil, startFake, untilShown;
import 'fixtures.dart'
    show TestStore, cloudIn, cloudWith, homes, suggestions, userBlock;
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

Future<rs.CreditsSummary> showNewChatOnPhone(
  WidgetTester tester,
  Size size,
) async {
  await phone(tester, size: size);
  await (FontLoader(
    "Hubot Sans",
  )..addFont(rootBundle.load("fonts/Hubot-Sans.ttf"))).load();
  const safe = FakeViewPadding(top: 62, bottom: 34);
  tester.view.padding = safe;
  tester.view.viewPadding = safe;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final t = TestStore()..signIn();
  final model = models.first;
  t.apply(rs.SettingsUpdate(settings: settingsNaming(model.id)));
  t.apply(
    rs.ModelsUpdate(
      models: [
        rs.ModelView(
          id: model.id,
          name: model.name,
          default_: true,
          seesImages: model.seesImages,
          level: rs.PrivacyLevelView.tee,
          efforts: const ["low", "high"],
        ),
      ],
    ),
  );
  final summary = creditSummary(
    left: 15345,
    refill: rs.WeeklyCreditsRefill(at: refillAt),
  );
  t.store.credits.value = creditsView(null, summary: summary);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: SafeArea(
          bottom: false,
          child: ChatPane(store: t.store, leading: const BackButton()),
        ),
      ),
    ),
  );
  return summary;
}

/// Where each line of `text` is on the screen.
List<Rect> linesOf(RenderParagraph text) {
  final lines = <double, Rect>{};
  for (final box in text.getBoxesForSelection(
    TextSelection(baseOffset: 0, extentOffset: text.text.toPlainText().length),
    boxHeightStyle: BoxHeightStyle.max,
  )) {
    final rect = box.toRect().shift(text.localToGlobal(Offset.zero));
    lines.update(
      rect.top,
      (line) => line.expandToInclude(rect),
      ifAbsent: () => rect,
    );
  }
  return lines.values.toList();
}

final someWeekly = rs.AllowanceView(
  left: "3,000",
  size: "5,000",
  percentUsed: 40,
  usedUp: false,
  resetsAt: refillAt,
);

const extraAfterWeekly =
    "Used after weekly credits. They carry over from week to week.";
const extraKept = "Extra credits are kept, and work again with a plan.";

Future<void> creditOrder(
  WidgetTester tester,
  List<Finder> lines, {
  bool checkText = false,
}) async {
  final scrollable = find.descendant(
    of: find.byType(CreditsPage),
    matching: find.byWidgetPredicate(
      (widget) =>
          widget is Scrollable && widget.axisDirection == AxisDirection.down,
    ),
  );
  expect(scrollable, findsOne);
  final position = tester.state<ScrollableState>(scrollable).position;
  final tops = <double>[];
  for (final line in lines) {
    await tester.scrollUntilVisible(line, 100, scrollable: scrollable);
    expect(line, findsOne);
    tops.add(tester.getTopLeft(line).dy + position.pixels);
    if (checkText) {
      expect(
        tester.renderObject<RenderParagraph>(line).didExceedMaxLines,
        isFalse,
      );
      expectReadableText(tester);
    }
  }
  expect(tops, orderedEquals([...tops]..sort()));
  expect(find.text("Credit breakdown", skipOffstage: false), findsNothing);
  expect(tester.takeException(), isNull);
}

void main() {
  const see = rs.CreditsAction.seePlan;
  const buy = rs.CreditsAction.buyCredits;
  const review = rs.CreditsAction.reviewPayment;
  const add = rs.CreditsAction.addEmail;
  const none = rs.CreditsAction.none;
  for (final theme in [LxTheme.light(), LxTheme.dark()]) {
    for (final scale in [1.0, 3.12]) {
      testWidgets(
        "credit panels fit at $scale in ${theme.brightness}",
        (tester) async {
          await phone(tester, size: const Size(320, 640));
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          final t = TestStore()..signIn();
          t.store.credits.value = creditsView(
            null,
            plan: activePlan(refillAt, allowance: someWeekly),
            summary: creditSummary(
              action: buy,
              left: 15345,
              plan: rs.RenewsCreditsPlan(at: refillAt),
              refill: rs.WeeklyCreditsRefill(at: refillAt),
              saved: 12345,
            ),
          );
          await show(tester, t, credits: true, theme: theme);
          final title = tester.renderObject<RenderParagraph>(
            find.text("Credits"),
          );
          expect(title.didExceedMaxLines, isFalse);
          await creditOrder(tester, [
            find.text("Active"),
            find.text("15,345 credits left"),
            find.text("Weekly credits"),
            find.text("3,000 of 5,000 left"),
            find.textContaining("Refills "),
            find.text("Extra credits"),
            find.text("12,345"),
            find.text(extraAfterWeekly),
            find.text("Buy extra credits"),
            find.text("Manage plan"),
          ], checkText: true);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.android),
      );
    }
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
  for (final (plan, word, lines) in [
    (rs.RenewsCreditsPlan(at: refillAt), "Active", ["Renews on $date."]),
    (
      rs.EndsCreditsPlan(at: refillAt, filesAt: refillAt),
      "Active",
      [
        "Ends on $date.",
        "Cloud files may be deleted from $date. Your chats stay.",
      ],
    ),
    (
      rs.ComplimentaryCreditsPlan(until: refillAt),
      "Active",
      ["Free until $date."],
    ),
    (
      rs.PaymentDueCreditsPlan(
        since: refillAt,
        graceUntil: refillAt,
        paused: false,
        failedPrice: r"$25",
      ),
      "Payment due",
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
      "Paused",
      ["Your plan payment is due.", "Paused since $date."],
    ),
    (
      rs.AppleRetryingCreditsPlan(since: refillAt),
      "Paused",
      ["Apple has been retrying your payment since $date."],
    ),
    (rs.EndedCreditsPlan(at: refillAt), "Ended", ["Ended on $date."]),
    (
      const rs.UnknownCreditsPlan(),
      "Unknown",
      ["The plan status is unavailable."],
    ),
  ]) {
    testWidgets("Credits shows ${lines.first}", (tester) async {
      final t = TestStore()..signIn();
      t.store.credits.value = creditsView(
        null,
        summary: creditSummary(plan: plan, left: 3000, saved: 17),
      );
      await show(tester, t, credits: true);
      await creditOrder(tester, [
        find.text(word),
        ...lines.map(find.text),
        find.text("3,000 credits left"),
        find.text("Extra credits"),
        find.text("17"),
        find.text("Manage plan"),
      ]);
      expect(find.byType(PlanPanel), findsNothing);
    });
  }

  for (final (scenario, status, balance, weekly, fill, extra, about) in const [
    (
      "signed_in",
      "Active",
      "15,345 credits left",
      "3,000",
      0.6,
      "12,345",
      extraAfterWeekly,
    ),
    ("plan_no_extra", "Active", "3,000 credits left", "3,000", 0.6, null, null),
    (
      "plan_extra_in_use",
      "Active",
      "8,765 credits left",
      "0",
      0.0,
      "8,765",
      extraAfterWeekly,
    ),
    (
      "plan_week_spent",
      "Active",
      "Out of credits",
      "0",
      0.0,
      "0",
      extraAfterWeekly,
    ),
    (
      "plan_used_up",
      "Active",
      "Out of credits",
      "0",
      0.0,
      "0",
      extraAfterWeekly,
    ),
    ("free_day_left", "Free", "62 credits left", null, null, null, null),
    ("plan_none", "No plan", "Out of credits", null, null, "12,345", extraKept),
    (
      "plan_due_card",
      "Payment due",
      "15,345 credits left",
      "3,000",
      0.6,
      "12,345",
      extraAfterWeekly,
    ),
    (
      "plan_paused",
      "Paused",
      "Out of credits",
      null,
      null,
      "12,345",
      "Extra credits are kept, and work again once the plan is paid.",
    ),
    ("plan_lapsed", "Ended", "Out of credits", null, null, "12,345", extraKept),
    (
      "plan_apple_retrying",
      "Paused",
      "Out of credits",
      null,
      null,
      "12,345",
      extraKept,
    ),
    (
      "computer_deleted",
      "Ended",
      "Out of credits",
      null,
      null,
      "12,345",
      extraKept,
    ),
    ("no_credit", "Active", "Out of credits", "0", 0.0, "0", extraAfterWeekly),
  ]) {
    testWidgets(
      "Credits parts for $scenario",
      (tester) async {
        await phone(tester, size: const Size(390, 844));
        final pays = scenario == "plan_no_extra"
            ? rs.Pays.elsewhere
            : rs.Pays.here;
        final store = startFake(scenario, pays: pays);
        await drawUntil(tester, () => store.credits.value?.summary != null);
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: CreditsPage(store: store),
          ),
        );

        final weeklyHeading = find.text("Weekly credits");
        final extraHeading = find.text("Extra credits");
        final figure = "$weekly of 5,000 left";
        final weeklyNote = switch (scenario) {
          "plan_due_card" => null,
          "plan_used_up" =>
            "Over by 1,234 credits, paid first from next week's credits. "
                "Refills ",
          "plan_extra_in_use" ||
          "plan_week_spent" ||
          "no_credit" => "Used up. Refills ",
          _ => "Refills ",
        };
        final buyButton = find.widgetWithText(
          OutlinedButton,
          "Buy extra credits",
        );
        final canBuy = pays == rs.Pays.here && status == "Active";
        await creditOrder(tester, [
          find.text(status),
          find.text(balance),
          if (scenario == "free_day_left") find.textContaining("Back to 100"),
          if (scenario == "plan_used_up") find.text("You owe 1,234 credits."),
          if (scenario == "no_credit") find.text("You owe 420 credits."),
          if (weekly != null) ...[
            weeklyHeading,
            find.text(figure),
            if (weeklyNote != null) find.textContaining(weeklyNote),
          ],
          if (extra != null) ...[
            extraHeading,
            find.text(extra),
            find.text(about!),
          ],
          if (canBuy) buyButton,
          find.text(
            status == "Free" || status == "No plan"
                ? "Plan details"
                : "Manage plan",
          ),
          find.text("Payment methods"),
        ]);
        expect(weeklyHeading, weekly == null ? findsNothing : findsOne);
        expect(extraHeading, extra == null ? findsNothing : findsOne);
        expect(buyButton, canBuy ? findsOne : findsNothing);
        final bar = find.byType(LinearProgressIndicator);
        if (fill == null) {
          expect(bar, findsNothing);
        } else {
          expect(tester.widget<LinearProgressIndicator>(bar).value, fill);
          expect(
            tester.widget<LinearProgressIndicator>(bar).semanticsLabel,
            figure,
          );
        }
        for (final heading in [
          if (weekly != null) weeklyHeading,
          if (extra != null) extraHeading,
        ]) {
          expect(
            find.ancestor(
              of: heading,
              matching: find.byWidgetPredicate(
                (widget) =>
                    widget is Semantics && widget.properties.header == true,
              ),
            ),
            findsOne,
          );
        }
        if (scenario == "plan_due_card") {
          expect(find.textContaining("Refills "), findsNothing);
          final manage = find.text("Manage plan");
          await tester.ensureVisible(manage);
          await tester.tap(manage);
          await tester.pump();
          expect(find.text("Buy extra credits"), findsOne);
        }
      },
      variant: TargetPlatformVariant.only(TargetPlatform.android),
    );
  }

  testWidgets("a whole week has a full bar with no unpromised refill", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.store.credits.value = creditsView(
      null,
      summary: creditSummary(
        plan: rs.EndsCreditsPlan(at: refillAt),
        left: 5000,
      ),
      plan: activePlan(
        refillAt,
        renews: false,
        allowance: rs.AllowanceView(
          size: "5,000",
          left: "5,000",
          percentUsed: 0,
          usedUp: false,
          resetsAt: refillAt,
        ),
      ),
    );
    await show(tester, t, credits: true);
    expect(find.text("5,000 of 5,000 left"), findsOne);
    expect(find.textContaining("Refills "), findsNothing);
    expect(find.text("Extra credits"), findsNothing);
    expect(
      tester
          .widget<LinearProgressIndicator>(find.byType(LinearProgressIndicator))
          .value,
      1,
    );
  });

  testWidgets("shows debt that weekly credits still cover", (tester) async {
    final t = TestStore()..signIn();
    t.store.credits.value = creditsView(
      null,
      summary: creditSummary(
        plan: rs.RenewsCreditsPlan(at: refillAt),
        left: 2000,
        owed: 1000,
      ),
      plan: activePlan(refillAt, allowance: someWeekly),
    );
    await show(tester, t, credits: true);
    await creditOrder(tester, [
      find.text("2,000 credits left"),
      find.text("You owe 1,000 credits."),
      find.text("3,000 of 5,000 left"),
    ]);
  });

  testWidgets("gives the Free trial notice and debt once", (tester) async {
    final t = TestStore()..signIn();
    t.store.credits.value = creditsView(
      rs.WhyOut.belowZero,
      summary: creditSummary(
        left: 0,
        owed: 420,
        standing: const rs.OutCreditsStanding(why: rs.WhyOut.belowZero),
        trialWaiting: 2500,
      ),
    );
    await show(tester, t, credits: true);
    await creditOrder(tester, [
      find.text("Free"),
      find.text("Out of credits"),
      find.text("You owe 420 credits."),
      find.text("Your trial's 2,500 credits will arrive on a later day."),
      find.text("Plan details"),
    ]);
    expect(find.textContaining("below zero"), findsNothing);
    expect(find.text("Weekly credits"), findsNothing);
    expect(find.text("Extra credits"), findsNothing);
  });

  testWidgets("Free shows the extra credits and the core's explanation", (
    tester,
  ) async {
    const about = "Your cloud computer runs on them.";
    final t = TestStore()..signIn();
    t.store.credits.value = creditsView(
      null,
      free: const rs.FreeView(balance: about, routines: "", routineWait: ""),
      summary: creditSummary(
        saved: 12345,
        refill: rs.DailyCreditsRefill(at: refillAt, credits: 100),
      ),
    );
    await show(tester, t, credits: true);
    await creditOrder(tester, [
      find.text("Free"),
      find.text("62 credits left"),
      find.textContaining("Daily credits go back to 100"),
      find.text("Extra credits"),
      find.text("12,345"),
      find.text(about),
    ]);
    expect(find.text("Weekly credits"), findsNothing);
    expect(find.text("Buy extra credits"), findsNothing);
  });

  testWidgets(
    "keeps an existing purchase with no new offer",
    (tester) async {
      final t = TestStore()..signIn();
      t.store.credits.value = creditsView(
        null,
        summary: creditSummary(plan: rs.RenewsCreditsPlan(at: refillAt)),
        plan: activePlan(refillAt, allowance: someWeekly),
        payment: const rs.PaymentView(
          purpose: rs.PaymentPurpose.topUp,
          method: rs.PayMethod.invoice,
          price: r"$40",
          state: rs.ExpiredPaymentState(),
        ),
      );
      await show(tester, t, credits: true);
      await creditOrder(tester, [
        find.text("Extra credits"),
        find.text("0"),
        find.textContaining("This invoice expired unpaid"),
      ]);
      expect(find.text("Buy extra credits"), findsNothing);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );

  for (final (width, scale) in const [
    (320.0, 1.0),
    (390.0, 1.0),
    (320.0, 3.12),
    (390.0, 3.12),
    (1190.0, 1.0),
  ]) {
    testWidgets(
      "composer refill wraps as a unit at $width pt and $scale text",
      (tester) async {
        await phone(tester, size: Size(width, 874));
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final hour = width == 320 ? 18 : 6;
        final ms = DateTime(
          now.year,
          now.month,
          now.day + 7,
          hour,
          59,
        ).millisecondsSinceEpoch;
        final summary = creditSummary(
          left: 15345,
          refill: rs.WeeklyCreditsRefill(at: ms ~/ 1000),
        );
        final t = TestStore()..signIn();
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: Scaffold(
              body: Padding(
                padding: const EdgeInsets.symmetric(horizontal: Space.s300),
                child: CreditStatus(
                  summary: summary,
                  store: t.store,
                  composer: const SizedBox.shrink(),
                ),
              ),
            ),
          ),
        );

        const amount = "15,345 credits left";
        final date = formatDay(ms, now: now);
        final time = formatTime(ms).replaceAll("\u202f", " ");
        final refill = "Weekly credits refill $date at $time";
        final paragraph = tester.renderObject<RenderParagraph>(
          find.textContaining(amount, findRichText: true),
        );
        final shown = paragraph.text
            .toPlainText(includeSemanticsLabels: false)
            .replaceAll("\u00a0", " ");
        Set<double> linesOf(String words) {
          final start = shown.indexOf(words);
          expect(start, greaterThanOrEqualTo(0));
          return paragraph
              .getBoxesForSelection(
                TextSelection(
                  baseOffset: start,
                  extentOffset: start + words.length,
                ),
                boxHeightStyle: BoxHeightStyle.max,
              )
              .map((box) => box.bottom)
              .toSet();
        }

        final inline = width == 1190;
        expect(shown, inline ? "$amount · $refill" : "$amount\n$refill");
        expect(paragraph.didExceedMaxLines, isFalse);
        final amountLines = linesOf(amount);
        final refillLines = linesOf(refill);
        if (inline) {
          expect(linesOf(shown), hasLength(1));
        } else {
          expect(refillLines.first, greaterThan(amountLines.last));
          expect(refillLines.length, scale == 1 ? 1 : greaterThan(1));
        }
        expect(linesOf(date), hasLength(1));
        expect(linesOf(time), hasLength(1));
        expect(
          find.bySemanticsLabel(
            "$amount, weekly credits refill $date at $time.",
          ),
          findsOne,
        );
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );
  }

  for (final size in const [Size(390, 844), Size(320, 568)]) {
    testWidgets(
      "new phone chat shows a whole logo or none at ${size.width} points",
      (tester) async {
        await showNewChatOnPhone(tester, size);
        final welcome = find.byType(NewChatWelcome);
        final logo = find.descendant(
          of: welcome,
          matching: find.byType(LxLogo),
        );
        expect(logo, findsOne);

        tester.platformDispatcher.textScaleFactorTestValue = 3.12;
        await tester.pumpAndSettle();
        if (logo.evaluate().isNotEmpty) {
          final paragraph = tester.renderObject<RenderParagraph>(
            find.descendant(of: logo, matching: find.byType(RichText)),
          );
          final name = paragraph.text.toPlainText();
          final start = name.indexOf("lexe.bot");
          expect(start, greaterThanOrEqualTo(0));
          expect(
            paragraph.getBoxesForSelection(
              TextSelection(baseOffset: start, extentOffset: start + 8),
            ),
            hasLength(1),
          );
          final bounds = tester.getRect(welcome);
          final drawn = tester.getRect(logo);
          expect(drawn.left, greaterThanOrEqualTo(bounds.left));
          expect(drawn.right, lessThanOrEqualTo(bounds.right));
          expect(drawn.top, greaterThanOrEqualTo(bounds.top));
          expect(drawn.bottom, lessThanOrEqualTo(bounds.bottom));
        }
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    testWidgets(
      "new phone chat cuts no words at ${size.width} points",
      (tester) async {
        await showNewChatOnPhone(tester, size);
        tester.platformDispatcher.textScaleFactorTestValue = 3.12;
        await tester.pumpAndSettle();
        final welcome = tester.getRect(find.byType(NewChatWelcome));
        final belowHeader =
            size.height - tester.getBottomLeft(find.byType(ChatHeader)).dy;
        final composer = find.byType(Composer);
        debugPrint(
          "At ${size.width} × ${size.height}: "
          "welcome ${welcome.height} / $belowHeader, "
          "composer ${tester.getSize(composer).height}",
        );

        // The welcome shows each line of its text whole, or none of it.
        for (final text in tester.renderObjectList<RenderParagraph>(
          find.descendant(
            of: find.byType(NewChatWelcome),
            matching: find.byType(RichText),
          ),
        )) {
          for (final line in linesOf(text)) {
            expect(
              line.top >= welcome.top && line.bottom <= welcome.bottom ||
                  line.top >= welcome.bottom,
              isTrue,
              reason: "${text.text.toPlainText()}: $line in $welcome",
            );
          }
        }
        final heading = tester.getRect(find.text("What should we do?"));
        expect(heading.top, greaterThanOrEqualTo(welcome.top));
        expect(heading.bottom, lessThanOrEqualTo(welcome.bottom));

        // The hint starts at its first word, on the field's one line.
        final hint = tester.renderObject<RenderParagraph>(
          find.text("Ask lexe.bot to do something"),
        );
        expect(linesOf(hint), hasLength(1));
        final word = hint
            .getBoxesForSelection(
              const TextSelection(baseOffset: 0, extentOffset: 3),
            )
            .single
            .toRect()
            .shift(hint.localToGlobal(Offset.zero));
        final field = tester.getRect(find.byType(TextField));
        final controls = tester.getRect(find.byType(CreditStatus));
        for (final bounds in [field, controls]) {
          expect(word.top, greaterThanOrEqualTo(bounds.top));
          expect(word.bottom, lessThanOrEqualTo(bounds.bottom));
          expect(word.left, greaterThanOrEqualTo(bounds.left - 0.1));
          expect(word.right, lessThanOrEqualTo(bounds.right + 0.1));
        }

        // The pickers share a row, each with its name on one line.
        final pickers = [
          for (final label in [
            "Model: ${models.first.name}",
            "Reasoning effort: Default",
          ])
            find.byTooltip(label),
        ];
        for (final picker in pickers) {
          expect(picker.hitTestable(), findsOne);
          for (final text in tester.renderObjectList<RenderParagraph>(
            find.descendant(of: picker, matching: find.byType(RichText)),
          )) {
            expect(linesOf(text), hasLength(1));
            expect(text.didExceedMaxLines, isFalse);
          }
        }
        expect(
          tester.getCenter(pickers.first).dy,
          tester.getCenter(pickers.last).dy,
        );

        // As much room as an open chat's messages get.
        final share = size.width < 390 ? 0.4 : 0.6;
        expect(welcome.height, greaterThanOrEqualTo(belowHeader * share));

        // What starts below the fold is a scroll away.
        final suggestion = find.text(suggestions.first);
        await tester.ensureVisible(suggestion);
        await tester.pumpAndSettle();
        expect(suggestion.hitTestable(at: Alignment.topCenter), findsOne);
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    testWidgets(
      "new phone chat keeps its standard layout at ${size.width} points",
      (tester) async {
        await showNewChatOnPhone(tester, size);
        final top = tester.getTopLeft(find.byType(NewChatWelcome)).dy;
        final rects = size.width < 390
            ? const [
                Rect.fromLTRB(0, 0, 320, 200),
                Rect.fromLTRB(68.8, 32, 251.2, 68),
                Rect.fromLTRB(49.3, 84, 270.7, 112),
                Rect.fromLTRB(56, 193, 264, 235),
                Rect.fromLTRB(12, 252, 308, 404),
                Rect.fromLTRB(30, 256, 290, 304),
                Rect.fromLTRB(68, 304, 244, 352),
                Rect.fromLTRB(68, 352, 139.4, 396),
              ]
            : const [
                Rect.fromLTRB(0, 0, 390, 520),
                Rect.fromLTRB(103.8, 62, 286.2, 98),
                Rect.fromLTRB(84.3, 114, 305.7, 142),
                Rect.fromLTRB(56, 223, 334, 265),
                Rect.fromLTRB(12, 572, 378, 680),
                Rect.fromLTRB(30, 576, 360, 624),
                Rect.fromLTRB(68, 624, 242.6, 672),
                Rect.fromLTRB(242.6, 626, 314, 670),
              ];
        for (final (i, part) in [
          find.byType(NewChatWelcome),
          find.byType(LxLogo),
          find.text("What should we do?"),
          find.text(suggestions.first),
          find.byType(Composer),
          find.byType(TextField),
          find.byTooltip("Model: ${models.first.name}"),
          find.byTooltip("Reasoning effort: Default"),
        ].indexed) {
          expect(
            tester.getRect(part).translate(0, -top),
            rectMoreOrLessEquals(rects[i], epsilon: 0.1),
            reason: "$part",
          );
        }
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    testWidgets(
      "new phone chat shows a whole refill or none at ${size.width} points",
      (tester) async {
        final summary = await showNewChatOnPhone(tester, size);
        const amount = "15,345 credits left";
        final refill = refillLine(summary)!;
        final label = find.textContaining(amount, findRichText: true);
        RenderParagraph paragraph() =>
            tester.renderObject<RenderParagraph>(label);
        String shown() => paragraph().text
            .toPlainText(includeSemanticsLabels: false)
            .replaceAll("\u00a0", " ");
        expect(shown(), anyOf("$amount · $refill", "$amount\n$refill"));

        tester.platformDispatcher.textScaleFactorTestValue = 3.12;
        await tester.pumpAndSettle();
        expect(shown(), amount);
        expect(paragraph().didExceedMaxLines, isFalse);
        expect(
          find.bySemanticsLabel("$amount, w${refill.substring(1)}."),
          findsOne,
        );
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    testWidgets(
      "open chat keeps room for messages at ${size.width} points",
      (tester) async {
        await phone(tester, size: size);
        const safe = FakeViewPadding(top: 62, bottom: 34);
        tester.view.padding = safe;
        tester.view.viewPadding = safe;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final model = models.first;
        final t = TestStore()..signIn();
        t.apply(rs.SettingsUpdate(settings: settingsNaming(model.id)));
        t.apply(rs.HomesUpdate(homes: [cloudWith(homes.first.files)]));
        t.apply(
          rs.ModelsUpdate(
            models: [
              rs.ModelView(
                id: model.id,
                name: model.name,
                default_: true,
                seesImages: model.seesImages,
                level: rs.PrivacyLevelView.tee,
                efforts: const ["low", "high"],
              ),
            ],
          ),
        );
        t.openChat([
          userBlock("u", "Did Hatch reply to my work email?"),
          offerBlock(why: "To look for Hatch's reply in your work mail"),
        ]);
        t.apply(
          rs.ChatUpdate(
            chat: rs.ChatView(
              id: "a",
              home: "cloud",
              title: "Work mail at HEY",
              run: rs.RunView.waitingApproval,
              modelQuiet: false,
              pending: false,
              held: false,
              browser: false,
              level: rs.PrivacyLevelView.tee,
              model: model.id,
            ),
          ),
        );
        final refillAt =
            DateTime(
              now.year,
              now.month,
              now.day + 7,
              7,
              24,
            ).millisecondsSinceEpoch ~/
            1000;
        final summary = creditSummary(
          left: 15345,
          refill: rs.WeeklyCreditsRefill(at: refillAt),
        );
        t.store.credits.value = creditsView(null, summary: summary);
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: Scaffold(
              body: SafeArea(
                bottom: false,
                child: ChatPane(store: t.store, leading: const BackButton()),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        const amount = "15,345 credits left";
        final refill = refillLine(summary)!;
        final balance = find.textContaining(amount, findRichText: true);
        final plain = tester
            .renderObject<RenderParagraph>(balance)
            .text
            .toPlainText(includeSemanticsLabels: false)
            .replaceAll("\u00a0", " ");
        expect(plain, anyOf("$amount · $refill", "$amount\n$refill"));
        expect(find.text("Reply to lexe.bot"), findsOne);

        tester.platformDispatcher.textScaleFactorTestValue = 3.12;
        await tester.pumpAndSettle();
        final messageHeight = tester.getSize(find.byType(BlockListView)).height;
        final belowHeader =
            size.height - tester.getBottomLeft(find.byType(ChatHeader)).dy;
        final composer = find.byType(Composer);
        debugPrint(
          "At ${size.width} × ${size.height}: "
          "messages $messageHeight / $belowHeader, "
          "credits ${tester.getSize(balance).height}, "
          "composer ${tester.getSize(composer).height}",
        );
        expect(messageHeight, greaterThanOrEqualTo(belowHeader * 0.4));
        expect(
          tester
              .renderObject<RenderParagraph>(balance)
              .text
              .toPlainText(includeSemanticsLabels: false),
          amount,
        );
        expect(
          find.bySemanticsLabel("$amount, w${refill.substring(1)}."),
          findsOne,
        );
        final controls = find.byType(CreditStatus);
        final visible = tester.getRect(controls);
        expect(visible.bottom, lessThanOrEqualTo(size.height - safe.bottom));
        expect(
          tester.getRect(composer).bottom,
          lessThanOrEqualTo(visible.bottom),
        );
        final field = tester.state<EditableTextState>(
          find.byType(EditableText),
        );
        expect(
          tester.getSize(find.byType(TextField)).height,
          greaterThanOrEqualTo(field.renderEditable.preferredLineHeight),
        );
        for (final text in tester.renderObjectList<RenderParagraph>(
          find.descendant(of: controls, matching: find.byType(RichText)),
        )) {
          expect(text.didExceedMaxLines, isFalse);
          final bounds = text.localToGlobal(Offset.zero) & text.size;
          expect(bounds.top, greaterThanOrEqualTo(visible.top));
          expect(bounds.bottom, lessThanOrEqualTo(visible.bottom));
        }
        for (final label in [
          "Attach files",
          "Model: ${model.name}",
          "Reasoning effort: Default",
          "Stop",
        ]) {
          expect(find.byTooltip(label).hitTestable(), findsOne);
        }
        expect(tester.takeException(), isNull);

        final low = find.text("Only 8 credits left", findRichText: true);
        t.store.credits.value = creditsView(
          null,
          summary: creditSummary(
            left: 8,
            standing: const rs.LowCreditsStanding(),
            refill: summary.refill,
          ),
        );
        await tester.pumpAndSettle();
        final warning = tester.renderObject<RenderParagraph>(low);
        final amountSpan =
            warning.text.getSpanForPosition(const TextPosition(offset: 0))!
                as TextSpan;
        expect(
          amountSpan.style?.color,
          LxPalette.of(tester.element(low)).fgWarning,
        );
        expect(warning.didExceedMaxLines, isFalse);
        expect(low.hitTestable(), findsOne);

        t.store.credits.value = creditsView(
          null,
          summary: creditSummary(
            left: 0,
            standing: const rs.OutCreditsStanding(why: rs.WhyOut.usedUp),
            refill: summary.refill,
            action: buy,
          ),
        );
        await tester.pumpAndSettle();
        final out = find.text("Out of credits. $refill.");
        final outParagraph = tester.renderObject<RenderParagraph>(out);
        expect(outParagraph.didExceedMaxLines, isFalse);
        final outViewport = tester.getRect(
          find
              .ancestor(of: out, matching: find.byType(SingleChildScrollView))
              .first,
        );
        // The reason starts on screen, and the rest of it is a scroll away.
        final reasonLines = linesOf(outParagraph);
        expect(reasonLines.first.top, greaterThanOrEqualTo(outViewport.top));
        expect(
          reasonLines.first.bottom,
          lessThanOrEqualTo(outViewport.bottom + 0.1),
        );
        await tester.dragFrom(
          outViewport.center,
          Offset(0, -outParagraph.size.height),
        );
        await tester.pumpAndSettle();
        expect(
          linesOf(outParagraph).last.bottom,
          lessThanOrEqualTo(outViewport.bottom + 0.1),
        );
        final buyCredits = find.text("Buy credits");
        await tester.ensureVisible(buyCredits);
        await tester.pumpAndSettle();
        expect(buyCredits.hitTestable(), findsOne);
        expect(find.byType(Composer), findsNothing);
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );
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
    "Buy extra credits shows App Store packs with their store prices",
    (tester) async {
      await openApple(
        tester,
        creditsView(
          null,
          summary: creditSummary(
            plan: rs.RenewsCreditsPlan(at: refillAt),
            action: buy,
          ),
          plan: activePlan(refillAt),
          offer: appleOffer,
        ),
      );
      await tester.tap(find.text("Buy extra credits"));
      await untilShown(tester, find.text(r"$11.99"));
      expect(find.text("10,000 credits"), findsOne);
      expect(find.byType(TextField), findsNothing);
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
        await tester.ensureVisible(find.text(refill));
        await tester.pumpAndSettle();
        expect(find.text("Only 8 credits left"), findsOne);
        expect(find.text(refill).hitTestable(), findsOne);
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
      final buyButton = find.widgetWithText(
        OutlinedButton,
        "Buy extra credits",
      );
      expect(buyButton, findsOne);
      await tester.tap(buyButton);
      await tester.pumpAndSettle();
      final amount = find.widgetWithText(TextField, "Amount");
      expect(tester.widget<TextField>(amount).focusNode!.hasFocus, isTrue);
      expect(find.text("Pay with"), findsOne);

      final cancel = find.text("Cancel");
      await tester.ensureVisible(cancel);
      Focus.of(tester.element(cancel)).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(amount, findsNothing);
      expect(
        tester.widget<OutlinedButton>(buyButton).focusNode!.hasFocus,
        isTrue,
      );
      expect(buyButton.hitTestable(), findsOne);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );
}
