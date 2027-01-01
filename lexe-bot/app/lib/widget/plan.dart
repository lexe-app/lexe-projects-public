// The Plan panel and the plan offer above Chats.
// Where the app takes no payment, as in the stores' builds, the panel keeps
// its facts, and in place of what would pay or arrange a payment says where
// the plan and extra credits are sold. Where it sells through Apple, as on
// iOS, Apple's buttons stand there, and the web's only in the US store.

import 'dart:async' show unawaited;
import 'dart:math' as math;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ActivePlanStanding,
        AllowanceView,
        ApplePackView,
        BuyCreditsIntent,
        CheckPaymentIntent,
        CreditsView,
        DuePlanStanding,
        EndedPlanStanding,
        FailedPaymentState,
        OfferView,
        PayPlanIntent,
        PaymentPurpose,
        PaymentView,
        PlanMethodCreditsChange,
        PlanView,
        RenewalCreditsChange,
        RetryPlanIntent,
        SetPlanMethodIntent,
        SetRenewalIntent,
        dollarWords,
        topUpCreditWords;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:lexe_bot/apple.dart'
    show ApplePlan, ApplePurchases, applePurchasesOf, manageAtApple;
import 'package:lexe_bot/credits.dart'
    show
        Choice,
        PlanKind,
        Standing,
        allowanceLine,
        allowed,
        appStoreMethod,
        appleRenewHint,
        appleRenews,
        appleRestartHint,
        appleRetryCard,
        cantPay,
        centsOf,
        chooserRows,
        dueCard,
        endNow,
        endedWords,
        extraAbout,
        extraActive,
        extraLabel,
        headline,
        keyOf,
        lacking,
        lastPlanLine,
        managesAtApple,
        methodHint,
        methodOf,
        onWebLine,
        opensStripe,
        payLabel,
        payWith,
        planKind,
        planOffer,
        planPayer,
        purchaseLine,
        renewalEnds,
        renewalLine,
        renews,
        restartHint,
        restoredLine,
        sells,
        sellsThroughApple,
        showsExtra,
        standing,
        startingDollars,
        summaryPlanPrice,
        termsLine,
        unknownPlan,
        useLabel;
import 'package:lexe_bot/places.dart' show Place, Places, placesOf;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/storefront.dart' as storefront;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/chooser.dart'
    show Chooser, ChooserState, LegendAs;
import 'package:lexe_bot/widget/components.dart'
    show
        Balanced,
        Spinner,
        UsageBar,
        WholeWords,
        confirmForGood,
        fitsWords,
        takesPayment,
        wordScaler;
import 'package:lexe_bot/widget/homes.dart' show computerDeleted;
import 'package:lexe_bot/widget/markdown.dart' show openLink;
import 'package:lexe_bot/widget/payment.dart'
    show
        Beside,
        Callout,
        Checks,
        CreditButton,
        KeepFocus,
        Look,
        PaymentPanel,
        ShowFocus,
        onPage,
        reveal;

/// Plan terms and controls for starting, paying, or renewing. The
/// standalone panel also shows weekly and extra credits.
class PlanPanel extends StatefulWidget {
  const PlanPanel({
    super.key,
    required this.store,
    required this.credits,
    this.full = true,
    this.showCreditParts = true,
    this.extraPurchase,
    this.end = 0,
  });

  final ClientStore store;
  final CreditsView credits;

  /// Shows the computer's deletion date when the plan has ended.
  final bool full;

  /// Shows amounts when there is no Credits overview above this panel.
  final bool showCreditParts;

  /// The purchase controls when the Credits overview leaves them here.
  final Widget? extraPurchase;

  /// The room under the last line.
  final double end;

  @override
  State<PlanPanel> createState() => _PlanPanelState();
}

/// Keeps the plan's payment chooser and its focus in step.
class _PlanPanelState extends State<PlanPanel> {
  /// The button that acted last here, which takes focus back as what it
  /// opened closes.
  FocusNode? opener;

  /// The chooser opened by a tap here, which then takes focus.
  bool opened = false;

  final FocusNode top = FocusNode(skipTraversal: true);
  final FocusNode startButton = FocusNode();
  final FocusNode changeButton = FocusNode();
  final FocusNode retryButton = FocusNode();
  final FocusNode retryPayment = FocusNode(skipTraversal: true);

  Places get places => placesOf(this.widget.store);

  /// The store's purchases through Apple, while the app sells through Apple.
  ApplePurchases? get apple => sellsThroughApple(this.widget.credits.offer)
      ? applePurchasesOf(this.widget.store)
      : null;

  @override
  void dispose() {
    for (final node in [
      this.top,
      this.startButton,
      this.changeButton,
      this.retryButton,
      this.retryPayment,
    ]) {
      node.dispose();
    }
    super.dispose();
  }

  void open(FocusNode from) {
    this.opener = from;
    this.opened = true;
    this.places.openChooser(Place.plan);
  }

  void start(Choice choice) =>
      this.places.startPayment(Place.plan, PayPlanIntent(by: payWith(choice)));

  /// Pays what is due with `choice`, or else makes it the plan's method; the
  /// same method again changes nothing, but on a free plan, whose renewal it
  /// turns on.
  void changeMethod(Choice choice) {
    final credits = this.widget.credits;
    final by = payWith(choice);
    final standing = credits.plan?.standing;
    if (standing is DuePlanStanding) {
      return this.places.startPayment(Place.plan, PayPlanIntent(by: by));
    }
    final free = standing is ActivePlanStanding && standing.free;
    final picked = credits.methods.plan;
    if (picked != null && keyOf(picked) == keyOf(by) && !free) {
      return this.places.close(Place.plan);
    }
    final intent = SetPlanMethodIntent(by: by);
    if (opensStripe(intent, credits)) {
      this.places.startPayment(Place.plan, intent);
    } else {
      this.places.setPlanMethod(by);
    }
  }

  void retry() {
    this.opener = this.retryButton;
    this.places.startPayment(Place.retry, const RetryPlanIntent());
  }

  /// Turns renewal on or off; off once the paid time is over ends the plan,
  /// once confirmed.
  Future<void> switchRenewal(bool on) async {
    this.opener = null;
    final due = this.widget.credits.plan?.standing is DuePlanStanding;
    if (!on && due) {
      final sure = await confirmForGood(
        this.context,
        title: endNow.title,
        body: endNow.body,
        action: endNow.confirmLabel,
      );
      if (!sure) return;
    }
    this.widget.store.dispatch(SetRenewalIntent(renews: on));
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      this.places,
      ?applePurchasesOf(this.widget.store),
    ]),
    builder: (context, _) => this.panel(context),
  );

  Widget panel(BuildContext context) {
    final p = LxPalette.of(context);
    final credits = this.widget.credits;
    final places = this.places;
    final kind = planKind(credits);
    final apple = this.apple;
    // Nothing here pays where the app takes no payment.
    final choosing =
        takesPayment &&
        kind != PlanKind.unknown &&
        places.isOpen(Place.plan, credits);
    // Without anything to pay by, no chooser opens.
    final canPay = chooserRows(credits).isNotEmpty;
    final retrying = places.paymentIn(Place.retry, credits);

    final text = context.fonts.fontUI.copyWith(
      color: p.foreground,
      height: 1.4,
    );
    final soft = text.copyWith(color: p.fgSecondary);

    Widget payChooser(String? hint, String price) => Chooser(
      places: places,
      credits: credits,
      place: Place.plan,
      legend: "How do you want to pay?",
      picked: credits.methods.plan,
      hint: hint,
      label: (choice) => payLabel(choice, price),
      focus: this.opened,
      act: this.start,
      onCancel: () => places.close(Place.plan),
    );

    // Where the app sells through Apple, Apple's button, which `hint` says
    // what it pays for over; where it takes no payment, where the web sells
    // the plan.
    Widget? startButton(
      String label, {
      required bool wide,
      String Function(String price, int freeMonths)? hint,
    }) => apple != null
        ? AppleStart(
            apple: apple,
            credits: credits,
            label: label,
            hint: hint,
            wide: wide,
            web: canPay ? this.widget.store.server.web : null,
          )
        : !canPay
        ? null
        : takesPayment
        ? CreditButton(
            label: label,
            onPressed: () => this.open(this.startButton),
            look: Look.primary,
            wide: wide,
            focusNode: this.startButton,
          )
        : OnTheWeb(
            purpose: PaymentPurpose.plan,
            offer: credits.offer,
            web: this.widget.store.server.web,
            planPrice: credits.offer.planPrice,
          );

    final extra = this.widget.showCreditParts
        ? ExtraCredits(store: this.widget.store, credits: credits)
        : this.widget.extraPurchase;
    final List<Widget> children = switch (kind) {
      PlanKind.unknown => [Text(unknownPlan, style: text)],
      PlanKind.none => [
        if (lastPlanLine(
              credits,
              this.widget.store.homes.value,
              full: this.widget.full,
            )
            case final last?)
          Padding(
            padding: const EdgeInsets.only(bottom: Space.s200),
            child: Text(last, style: soft),
          ),
        _Offer(offer: credits.offer, apple: apple?.plan),
        if (choosing)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: payChooser(null, credits.offer.planPrice),
          )
        else
          ?startButton(
            apple != null ? "Subscribe" : "Start the plan",
            wide: true,
          ),
        ?extra,
      ],
      PlanKind.ended => [
        if (credits.plan?.standing case final EndedPlanStanding ended) ...[
          _Stands(
            children: [
              _Headline(endedWords(ended).headline),
              if (endedWords(ended).why case final why?) Text(why, style: soft),
            ],
          ),
          const SizedBox(height: Space.s300),
          Callout(lines: [endedWords(ended).deleted], bad: false, alert: false),
          const SizedBox(height: Space.s300),
          if (choosing)
            payChooser(
              restartHint(ended.comeback, credits.offer),
              ended.comeback.price,
            )
          else if (startButton(
                "Restart the plan",
                wide: false,
                hint: appleRestartHint,
              )
              case final button?)
            Align(alignment: Alignment.centerLeft, child: button),
          ?extra,
        ],
      ],
      PlanKind.subscribed => [
        this.stands(context, credits, retrying: retrying, canPay: canPay),
        ?extra,
        this.settings(context, credits, choosing: choosing, canPay: canPay),
      ],
    };
    final restore = apple != null && kind != PlanKind.unknown;
    if (restore) children.add(_Restore(apple: apple));
    // What the panel ends in may have tap room of its own under it.
    final own = restore
        ? apple.restored == null
              ? CreditButton.tapRoom(context, small: true)
              : 0.0
        : kind != PlanKind.subscribed && takesPayment && canPay && extra == null
        ? CreditButton.tapRoom(context)
        : 0.0;

    // Focus that went with what closed goes to the button that acted, or,
    // once that went as the plan changed, to the panel's top; "Retry now"'s
    // goes to its payment. An open chooser keeps focus.
    return KeepFocus(
      watch: (credits, choosing),
      target: () {
        if (choosing) return null;
        return onPage(this.retryPayment) ?? onPage(this.opener) ?? this.top;
      },
      child: Padding(
        padding: EdgeInsets.fromLTRB(
          Space.s400,
          0,
          Space.s400,
          math.max(0, this.widget.end - own),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          // Its top takes focus where nothing else can.
          children: [
            Focus(focusNode: this.top, child: children.first),
            ...children.skip(1),
          ],
        ),
      ),
    );
  }

  /// Where a subscribed plan stands: its headline, a payment that is due,
  /// the terms and the week's subscription credits, as one group.
  Widget stands(
    BuildContext context,
    CreditsView credits, {
    required PaymentView? retrying,
    required bool canPay,
  }) {
    final p = LxPalette.of(context);
    final soft = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      height: 1.4,
    );
    final due = switch (credits.plan?.standing) {
      DuePlanStanding(:final due) => due,
      _ => null,
    };
    final card = due == null
        ? appleRetryCard(credits)
        : dueCard(due, tried: this.places.tried);
    final allowance = credits.plan?.allowance;
    final apple = this.apple;
    return _Stands(
      children: [
        _Headline(headline(credits)),
        if (card != null)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200, bottom: Space.s100),
            child: Callout(
              title: card.heading,
              lines: card.said,
              after: card.after,
              bad: card.bad,
              children: [
                if (due == null)
                  _Manage(store: this.widget.store)
                else if (retrying != null)
                  Focus(
                    focusNode: this.retryPayment,
                    child: PaymentPanel(
                      payment: retrying,
                      onCheck: () => this.widget.store.dispatch(
                        const CheckPaymentIntent(),
                      ),
                      onDismiss: this.places.dismissPayment,
                      onAgain: () => this.places.payAgain(Place.retry),
                    ),
                  )
                else if (!takesPayment && canPay)
                  OnTheWeb(
                    purpose: apple != null
                        ? PaymentPurpose.card
                        : PaymentPurpose.plan,
                    offer: credits.offer,
                    web: this.widget.store.server.web,
                    planPrice: summaryPlanPrice(credits.summary),
                  )
                else if (planPayer(credits) != null)
                  Padding(
                    padding: const EdgeInsets.only(top: Space.s100),
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: CreditButton(
                        label: "Retry now",
                        onPressed: this.retry,
                        small: true,
                        focusNode: this.retryButton,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        Balanced(
          child: Text(termsLine(credits, apple: apple), style: soft),
        ),
        if (this.widget.showCreditParts && allowance != null)
          _Allowance(allowance: allowance),
      ],
    );
  }

  /// A subscribed plan's two settings, under one rule: its payment method,
  /// which a chooser in place changes, and its renewal's switch.
  Widget settings(
    BuildContext context,
    CreditsView credits, {
    required bool choosing,
    required bool canPay,
  }) {
    final p = LxPalette.of(context);
    final places = this.places;
    final method = methodOf(credits, credits.methods.plan);
    final payer = planPayer(credits);
    final due = switch (credits.plan?.standing) {
      DuePlanStanding(:final due) => due,
      _ => null,
    };
    final change = credits.changing;
    final renewal = renewalLine(credits);
    final ends = renewalEnds(credits);
    final name = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontVariations: [context.fonts.weightMedium],
    );
    final hint = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final why = method?.wallet == null ? null : cantPay(method!.wallet!);
    final atApple = appleRenews(credits);
    final apple = this.apple;

    const methodTitle = "Payment method";
    final plain = context.fonts.fontUI.copyWith(color: p.fgSecondary);
    final warns = hint.copyWith(color: p.fgWarning);
    final methodSetting = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s300,
      children: [
        Beside(
          words: MergeSemantics(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: Space.s100,
              children: [
                WholeWords(methodTitle, style: name),
                if (!choosing) ...[
                  if (atApple)
                    Text(appStoreMethod, style: plain)
                  else if (method != null)
                    Row(
                      children: [
                        ExcludeSemantics(
                          child: Icon(
                            method.wallet == null
                                ? LxIcons.card
                                : LxIcons.wallet,
                            size: 16,
                            color: p.fgSecondary,
                          ),
                        ),
                        const SizedBox(width: Space.s200),
                        Flexible(child: WholeWords(method.name, style: plain)),
                      ],
                    )
                  else
                    Text("None yet", style: plain),
                  if (why != null) Text(why, style: warns),
                ],
              ],
            ),
          ),
          texts: [
            (methodTitle, name),
            if (method != null) (method.name, plain),
            if (why != null) (why, warns),
          ],
          action: !choosing && canPay && takesPayment && !atApple
              ? CreditButton(
                  label: method == null ? "Choose" : "Change",
                  onPressed: () => this.open(this.changeButton),
                  small: true,
                  focusNode: this.changeButton,
                )
              : null,
        ),
        if (choosing)
          Chooser(
            places: places,
            credits: credits,
            place: Place.plan,
            legend: "Payment method",
            legendAs: LegendAs.hidden,
            picked: credits.methods.plan,
            hint: methodHint(credits),
            label: (choice) =>
                due != null ? payLabel(choice, due.price) : useLabel(choice),
            busy: change is PlanMethodCreditsChange ? "Saving…" : null,
            focus: this.opened,
            act: this.changeMethod,
            onCancel: () => places.close(Place.plan),
          ),
      ],
    );

    final switching = change is RenewalCreditsChange;
    // Where the app takes no payment, a renewal that is off can't be turned
    // on: its day stands in the switch's place. Only Apple's subscriptions
    // change Apple's.
    final showsSwitch = !atApple && (takesPayment || renews(credits));
    // Where the app sells through Apple, a plan that nothing renews may be
    // renewed through Apple, from the end of its paid months.
    final appleRenewal = switch (credits.plan) {
      PlanView(apple: null, standing: ActivePlanStanding(:final until))
          when apple != null && !renews(credits) =>
        AppleStart(
          apple: apple,
          credits: credits,
          label: "Subscribe",
          hint: (price, free) => appleRenewHint(price, free, until),
          wide: false,
          web: null,
        ),
      _ => null,
    };
    const renewalTitle = "Renew automatically";
    final renewalWords = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Space.s100,
      children: [
        WholeWords(renewalTitle, style: name),
        if (!showsSwitch && ends != null) Text(ends, style: plain),
        if (renewal != null) Balanced(child: Text(renewal, style: hint)),
        if (managesAtApple(credits)) _Manage(store: this.widget.store),
        if (appleRenewal != null)
          Padding(
            padding: const EdgeInsets.only(top: Space.s200),
            child: appleRenewal,
          ),
      ],
    );
    const spinner = Spinner();
    final renewalSwitch = Row(
      mainAxisSize: MainAxisSize.min,
      spacing: Space.s200,
      children: [
        if (switching) spinner,
        // While its change is under way, it looks disabled but keeps focus.
        Opacity(
          opacity: switching ? 0.5 : 1,
          child: Switch.adaptive(
            padding: EdgeInsets.zero,
            value: renews(credits),
            onChanged: payer == null
                ? null
                : (on) {
                    if (!switching) unawaited(this.switchRenewal(on));
                  },
          ),
        ),
      ],
    );
    // The switch goes under the words where a column beside it would split
    // one.
    final renewalSetting = MergeSemantics(
      child: !showsSwitch
          ? renewalWords
          : LayoutBuilder(
              builder: (context, room) {
                // Either platform's switch, and the spinner, so that the row
                // stays as it is while the switch's change is under way.
                final most = 60 + Space.s200 + spinner.size;
                const gap = Space.s400;
                final beside = fitsWords(context, room.maxWidth - most - gap, [
                  (renewalTitle, name),
                  if (renewal != null) (renewal, hint),
                ]);
                if (!beside) {
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: Space.s200,
                    children: [renewalWords, renewalSwitch],
                  );
                }
                return Row(
                  spacing: gap,
                  children: [
                    Expanded(child: renewalWords),
                    renewalSwitch,
                  ],
                );
              },
            ),
    );

    return Container(
      margin: const EdgeInsets.only(top: Space.s300),
      padding: const EdgeInsets.only(top: Space.s450),
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: p.border)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Space.s450,
        children: [
          methodSetting,
          // Due, with nothing to pay it: no switch, and no day it ends.
          if (showsSwitch || ends != null || renewal != null) renewalSetting,
        ],
      ),
    );
  }
}

/// Where a plan stands, first, and what goes with it, close together.
class _Stands extends StatelessWidget {
  const _Stands({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: Space.s100,
    children: this.children,
  );
}

/// The line that says where a plan stands, large.
class _Headline extends StatelessWidget {
  const _Headline(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Semantics(
    header: true,
    child: WholeWords(
      this.text,
      style: context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).foreground,
        fontSize: 22,
        height: 1.25,
        letterSpacing: -0.3,
        fontVariations: [context.fonts.weightSemiBold],
      ),
    ),
  );
}

/// The plan on offer: its price, large, with what that covers beside it,
/// what is paid after, then under a rule what the plan includes. Where the
/// app sells through Apple, as Apple sells it, `apple`.
class _Offer extends StatelessWidget {
  const _Offer({required this.offer, this.apple});

  final OfferView offer;
  final ApplePlan? apple;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final (:price, :covers, :after, :includes) = planOffer(
      this.offer,
      apple: this.apple,
    );
    final style = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size400,
    );
    final priceStyle = style.copyWith(
      fontSize: Fonts.size800,
      height: 1.15,
      letterSpacing: -1.0,
      fontVariations: [context.fonts.weightSemiBold],
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Space.s100,
      children: [
        // One text, so that a screen reader says it as one: "$25 a month".
        if (price != null)
          LayoutBuilder(
            builder: (context, room) => Text.rich(
              TextSpan(
                children: [
                  TextSpan(text: price, style: priceStyle),
                  TextSpan(text: " $covers"),
                ],
              ),
              style: style,
              textScaler: wordScaler(
                context,
                room.maxWidth,
                price,
                style: priceStyle,
              ),
            ),
          ),
        if (after != null)
          Text(
            after,
            style: context.fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size200,
            ),
          ),
        Container(
          margin: const EdgeInsets.symmetric(vertical: Space.s400),
          padding: const EdgeInsets.only(top: Space.s400),
          decoration: BoxDecoration(
            border: Border(top: BorderSide(color: p.border)),
          ),
          child: Checks(lines: includes, spacing: Space.s300),
        ),
      ],
    );
  }
}

/// This week's subscription credits: a bar filled to the share used, in
/// the warning color once they are used up, and when they reset.
class _Allowance extends StatelessWidget {
  const _Allowance({required this.allowance});

  final AllowanceView allowance;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final allowance = this.allowance;
    return Padding(
      padding: const EdgeInsets.only(top: Space.s300),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Space.s200,
        children: [
          UsageBar(
            value: allowance.percentUsed / 100,
            label: "Weekly credits",
            warn: allowance.usedUp,
          ),
          Text(
            allowanceLine(allowance),
            style: context.fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size200,
              height: 1.4,
            ),
          ),
        ],
      ),
    );
  }
}

/// Where extra-credit purchases are shown. The standalone plan includes
/// their balance. Credits supplies its own balance panel.
enum ExtraCreditsPlacement { plan, management, overview }

/// The extra-credit purchase controls and, in a standalone plan, its balance.
class ExtraCredits extends StatefulWidget {
  const ExtraCredits({
    super.key,
    required this.store,
    required this.credits,
    this.placement = ExtraCreditsPlacement.plan,
    this.offered = true,
    this.openOnMount = false,
  });

  final ClientStore store;
  final CreditsView credits;

  final ExtraCreditsPlacement placement;

  /// Whether a new purchase can start from the overview.
  final bool offered;

  /// Opens the purchase controls on arrival from the composer's limit.
  final bool openOnMount;

  @override
  State<ExtraCredits> createState() => _ExtraCreditsState();
}

/// Keeps the amount and purchase controls while the user pays.
class _ExtraCreditsState extends State<ExtraCredits>
    with WidgetsBindingObserver {
  final TextEditingController dollars = TextEditingController();
  final FocusNode amount = FocusNode();
  final FocusNode buyButton = FocusNode();
  final GlobalKey<ChooserState> chooser = GlobalKey();

  /// The amount's field, its label, which floats over the field's top edge,
  /// and the line under it that says what it buys.
  final GlobalKey field = GlobalKey();
  final GlobalKey label = GlobalKey();
  final GlobalKey buys = GlobalKey();

  /// The amount was submitted from a keyboard on the screen, so the button
  /// that pays comes into view once the keyboard has gone.
  bool submitted = false;

  /// Whether to show App Store purchases in place of the overview button.
  late bool appleOpen = this.widget.openOnMount;

  Places get places => placesOf(this.widget.store);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    this.dollars.text = this.places.dollars ?? "";
    this.dollars.addListener(this.typed);
    if (this.widget.openOnMount && this.widget.offered && takesPayment) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!this.mounted) return;
        final credits = this.widget.credits;
        if (extraActive(credits) && !this.places.isOpen(Place.extra, credits)) {
          this.open();
        }
      });
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    this.dollars.dispose();
    this.amount.dispose();
    this.buyButton.dispose();
    super.dispose();
  }

  /// The keyboard came, went or moved.
  @override
  void didChangeMetrics() {
    if (!this.amount.hasFocus && !this.submitted) return;
    // Once the page has its new height.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!this.mounted) return;
      if (this.amount.hasFocus) {
        this.showAmount();
      } else {
        this.showPay();
      }
    });
  }

  /// Brings the amount, its label and what it buys into view, or where there
  /// is no room for all, the label and the amount.
  void showAmount() {
    this.submitted = false;
    // The last wins.
    for (final part in [this.buys, this.field, this.label]) {
      if (part.currentContext case final context?) reveal(context);
    }
  }

  /// Brings the button that pays and "Cancel" into view after a submit, once
  /// the keyboard has gone, so that the amount above it stays in view if both fit.
  void showPay() {
    if (!this.submitted || View.of(this.context).viewInsets.bottom > 0) return;
    this.submitted = false;
    this.chooser.currentState?.showButtons();
  }

  /// Enter on a computer pays. The done key of a keyboard on the screen hides
  /// the methods it would pay with until it closes, so it only leads to the
  /// button that pays.
  void submit() {
    switch (defaultTargetPlatform) {
      case TargetPlatform.android || TargetPlatform.iOS:
        if (!allowed(centsOf(this.dollars.text), this.widget.credits.offer)) {
          return;
        }
        this.submitted = true;
        this.showPay();
      default:
        this.chooser.currentState?.go();
    }
  }

  /// Keeps what is typed, which leaving the page keeps.
  void typed() {
    if (this.places.dollars != null &&
        this.places.dollars != this.dollars.text) {
      this.places.setDollars(this.dollars.text);
    }
  }

  void open() {
    final starting = startingDollars(this.widget.credits.offer);
    this.places.setDollars(starting);
    this.dollars.text = starting;
    this.places.openChooser(Place.extra);
    // Once the form is built.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!this.mounted) return;
      this.amount.requestFocus();
      this.dollars.selection = TextSelection(
        baseOffset: 0,
        extentOffset: this.dollars.text.length,
      );
      this.showAmount();
    });
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      this.places,
      this.dollars,
      ?applePurchasesOf(this.widget.store),
    ]),
    builder: (context, _) => this.extra(context),
  );

  Widget extra(BuildContext context) {
    final p = LxPalette.of(context);
    final credits = this.widget.credits;
    final places = this.places;
    final placement = this.widget.placement;
    final showBalance = placement == ExtraCreditsPlacement.plan;
    if (showBalance && !showsExtra(credits)) return const SizedBox.shrink();
    final overview = placement == ExtraCreditsPlacement.overview;
    final offer = credits.offer;
    final active = extraActive(credits);
    final open = takesPayment && active && places.isOpen(Place.extra, credits);
    final apple = sellsThroughApple(offer)
        ? applePurchasesOf(this.widget.store)
        : null;
    final payment = places.paymentIn(Place.extra, credits);
    // The amount holds while its payment is under way.
    final paying = payment != null && payment.state is! FailedPaymentState;

    // Open for a payment this page didn't start, as after a restart, the
    // amount is the payment's.
    if (open && places.dollars == null) {
      final dollars =
          payment?.price?.replaceAll(RegExp(r"[$,]"), "") ??
          startingDollars(offer);
      places.dollars = dollars;
      this.dollars.text = dollars;
    }
    final cents = places.dollars == null ? null : centsOf(this.dollars.text);
    final ok = allowed(cents, offer);
    final price = ok ? dollarWords(cents: cents!) : null;
    final hint = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );

    final title = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontVariations: [context.fonts.weightMedium],
    );
    final balance = context.fonts.fontUI.copyWith(
      color: lacking(credits) ? p.error : p.fgSecondary,
      fontFeatures: [Fonts.featTabularNumbers],
    );
    final buy =
        this.widget.offered &&
            active &&
            !open &&
            (takesPayment || (overview && apple != null && !this.appleOpen))
        ? CreditButton(
            label: "Buy extra credits",
            onPressed: takesPayment
                ? this.open
                : () => this.setState(() => this.appleOpen = true),
            small: !overview,
            focusNode: this.buyButton,
          )
        : null;

    // Focus that went with the form goes to the button that opens it.
    return KeepFocus(
      watch: (open, credits),
      target: () => open ? null : this.buyButton,
      child: Container(
        margin: overview ? null : const EdgeInsets.only(top: Space.s300),
        padding: overview ? null : const EdgeInsets.only(top: Space.s450),
        decoration: overview
            ? null
            : BoxDecoration(
                border: Border(top: BorderSide(color: p.border)),
              ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Space.s100,
          children: [
            if (showBalance)
              Beside(
                words: MergeSemantics(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: Space.s100,
                    children: [
                      Semantics(
                        header: true,
                        child: Text("Extra credits", style: title),
                      ),
                      Text(credits.balance, style: balance),
                    ],
                  ),
                ),
                texts: [("Extra credits", title), (credits.balance, balance)],
                action: takesPayment ? buy : null,
              ),
            if (showBalance)
              if (extraAbout(credits) case final line?)
                Balanced(child: Text(line, style: hint)),
            if (!showBalance && buy != null)
              Align(alignment: Alignment.centerLeft, child: buy),
            if (active && apple != null && (!overview || this.appleOpen))
              _ApplePacks(apple: apple, packs: offer.apple!.packs),
            if (active &&
                !takesPayment &&
                (!overview || apple == null || this.appleOpen) &&
                chooserRows(credits, invoice: true).isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: Space.s200),
                child: OnTheWeb(
                  purpose: PaymentPurpose.topUp,
                  offer: offer,
                  web: this.widget.store.server.web,
                ),
              ),
            if (open && places.dollars != null)
              Padding(
                padding: const EdgeInsets.only(top: Space.s400),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: Space.s400,
                  children: [
                    Align(
                      alignment: Alignment.centerLeft,
                      child: SizedBox(
                        width: 240,
                        child: TextField(
                          key: this.field,
                          controller: this.dollars,
                          focusNode: this.amount,
                          readOnly: paying,
                          keyboardType: const TextInputType.numberWithOptions(
                            decimal: true,
                          ),
                          textInputAction: TextInputAction.done,
                          onSubmitted: (_) => this.submit(),
                          decoration: InputDecoration(
                            label: Text("Amount", key: this.label),
                            prefixText: r"$ ",
                            helperText:
                                "From ${offer.topUpMin} to ${offer.topUpMax}",
                            helperMaxLines: 3,
                          ),
                        ),
                      ),
                    ),
                    Semantics(
                      liveRegion: true,
                      child: Text(
                        ok ? topUpCreditWords(cents: cents!) : "",
                        key: this.buys,
                        style: context.fonts.fontUI.copyWith(
                          color: p.foreground,
                          fontVariations: [context.fonts.weightMedium],
                        ),
                      ),
                    ),
                    Chooser(
                      key: this.chooser,
                      places: places,
                      credits: credits,
                      place: Place.extra,
                      legend: "Pay with",
                      legendAs: LegendAs.label,
                      invoice: true,
                      picked: credits.methods.topUp ?? credits.methods.plan,
                      disabled: !ok,
                      label: (choice) => extraLabel(choice, price),
                      act: (choice) {
                        if (!ok) return;
                        places.startPayment(
                          Place.extra,
                          BuyCreditsIntent(cents: cents!, by: payWith(choice)),
                        );
                      },
                      onCancel: () => places.close(Place.extra),
                    ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// What stands in the buttons that pay for `purpose` where the app takes no
/// payment: in the App Store's United States storefront, what the web sells
/// and a link to its credit page in the system browser; anywhere else, as in
/// the builds for Google Play and the Mac App Store, a line alone. Beside
/// Apple's buttons, only the first, in that storefront. Nothing until the
/// storefront, read on iOS as this is first drawn, answers.
class OnTheWeb extends StatefulWidget {
  const OnTheWeb({
    super.key,
    required this.purpose,
    required this.offer,
    required this.web,
    this.planPrice,
  });

  final PaymentPurpose purpose;
  final OfferView offer;
  final String? planPrice;

  /// The web app's origin.
  final String web;

  @override
  State<OnTheWeb> createState() => _OnTheWebState();
}

class _OnTheWebState extends State<OnTheWeb> {
  /// Whether the app may link to the web.
  final Future<bool> linked = defaultTargetPlatform == TargetPlatform.iOS
      ? storefront.inUnitedStates()
      : Future.value(false);

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: this.linked,
    builder: (context, answer) {
      final linked = answer.data;
      if (linked == null) return const SizedBox.shrink();
      final line = onWebLine(
        this.widget.purpose,
        this.widget.offer,
        linked: linked,
        planPrice: this.widget.planPrice,
      );
      if (line == null) return const SizedBox.shrink();
      final web = this.widget.web;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Space.s200,
        children: [
          Text(
            line,
            style: context.fonts.fontUI.copyWith(
              color: LxPalette.of(context).fgSecondary,
              fontSize: Fonts.size200,
              height: 1.4,
            ),
          ),
          if (linked)
            CreditButton(
              label: "Open ${Uri.parse(web).authority}",
              onPressed: () => unawaited(openLink("$web/credits")),
              small: true,
            ),
        ],
      );
    },
  );
}

/// Apple's button that buys the plan, with `hint` over it saying what its
/// price pays for, and what its purchase says under it; then, in the US
/// store, the web's price and link, if `web` is given. While the Apple
/// account pays for another lexe.bot account's plan, no button, as Apple
/// sells an Apple account one subscription.
class AppleStart extends StatelessWidget {
  const AppleStart({
    super.key,
    required this.apple,
    required this.credits,
    required this.label,
    required this.wide,
    required this.web,
    this.hint,
  });

  final ApplePurchases apple;
  final CreditsView credits;
  final String label;
  final bool wide;

  /// The web app's origin, where the web sells the plan.
  final String? web;

  /// What the plan's charge at `price` pays for, with the months free of
  /// Apple's offer to this Apple account.
  final String Function(String price, int freeMonths)? hint;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final soft = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      height: 1.4,
    );
    final apple = this.apple;
    final product = this.credits.offer.apple!.planProduct;
    final price = apple.price(product);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Space.s200,
      children: [
        if (apple.otherAccount)
          Balanced(
            child: Text(
              "This Apple account already pays for another lexe.bot "
              "account's plan.",
              style: soft,
            ),
          )
        else ...[
          if ((this.hint, price) case (final hint?, final price?))
            Balanced(
              child: Text(hint(price, apple.planFreeMonths), style: soft),
            ),
          _AppleBuy(
            apple: apple,
            product: product,
            label: (_) => this.label,
            look: Look.primary,
            wide: this.wide,
          ),
        ],
        if (this.web case final web?)
          OnTheWeb(
            purpose: PaymentPurpose.plan,
            offer: this.credits.offer,
            web: web,
            planPrice: this.credits.offer.planPrice,
          ),
      ],
    );
  }
}

/// Apple's packs of credit, a row each with its credit and its button at
/// Apple's price, and what its purchase says under it. Packs that StoreKit
/// doesn't sell don't show.
class _ApplePacks extends StatelessWidget {
  const _ApplePacks({required this.apple, required this.packs});

  final ApplePurchases apple;
  final List<ApplePackView> packs;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final apple = this.apple;
    final packs = this.packs;
    final text = context.fonts.fontUI.copyWith(color: p.foreground);
    if (packs.isEmpty) return const SizedBox.shrink();
    // Until StoreKit answers, if it can't, or if this Apple account can't
    // buy, one line says so for all of them.
    if (apple.products == null || apple.failed || apple.canBuy == false) {
      return Padding(
        padding: const EdgeInsets.only(top: Space.s300),
        child: _AppleBuy(
          apple: apple,
          product: packs.first.product,
          label: (price) => price,
          pack: packs.first.credit,
        ),
      );
    }
    return Padding(
      padding: const EdgeInsets.only(top: Space.s300),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Space.s300,
        children: [
          for (final pack in packs)
            if (apple.price(pack.product) != null)
              Beside(
                words: Text(pack.credit, style: text),
                texts: [(pack.credit, text)],
                action: _AppleBuy(
                  apple: apple,
                  product: pack.product,
                  label: (price) => price,
                  pack: pack.credit,
                ),
              ),
        ],
      ),
    );
  }
}

/// Apple's button that buys `product`, labeled by its price, with what its
/// purchase says under it. Without the price: a spinner while StoreKit is
/// read, or that it couldn't be, with a way to try again; or that this
/// Apple account can't buy.
class _AppleBuy extends StatelessWidget {
  const _AppleBuy({
    required this.apple,
    required this.product,
    required this.label,
    this.pack,
    this.look = Look.secondary,
    this.wide = false,
  });

  final ApplePurchases apple;
  final String product;
  final String Function(String price) label;

  /// A pack's credit, in words; null for the plan.
  final String? pack;

  final Look look;
  final bool wide;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final soft = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final apple = this.apple;
    final price = apple.price(this.product);
    if (apple.canBuy == false) {
      return Text("Purchases are turned off on this device.", style: soft);
    }
    if (apple.failed || (apple.products != null && price == null)) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Space.s200,
        children: [
          Text("The App Store didn't answer.", style: soft),
          CreditButton(
            label: "Try again",
            onPressed: () => unawaited(apple.load()),
            small: true,
          ),
        ],
      );
    }
    if (price == null) {
      return const Align(
        alignment: Alignment.centerLeft,
        child: Spinner(label: "Reading the App Store's prices"),
      );
    }

    final purchase = apple.purchases[this.product];
    final said = purchase == null
        ? null
        : purchaseLine(purchase, pack: this.pack);
    return Column(
      crossAxisAlignment: this.wide
          ? CrossAxisAlignment.stretch
          : CrossAxisAlignment.start,
      spacing: Space.s200,
      children: [
        CreditButton(
          label: this.label(price),
          onPressed: () => unawaited(apple.buy(this.product)),
          look: this.look,
          wide: this.wide,
          small: this.pack != null,
          busy: apple.busy(this.product),
        ),
        if (said != null)
          Semantics(
            liveRegion: true,
            child: Balanced(
              child: Text(
                said.line,
                style: soft.copyWith(color: said.bad ? p.error : null),
              ),
            ),
          ),
      ],
    );
  }
}

/// "Restore purchases", which links the Apple account's plan to this
/// account, and what it found.
class _Restore extends StatelessWidget {
  const _Restore({required this.apple});

  final ApplePurchases apple;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final restored = this.apple.restored;
    final said = restored == null ? null : restoredLine(restored);
    return Padding(
      padding: const EdgeInsets.only(top: Space.s400),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Space.s200,
        children: [
          CreditButton(
            label: "Restore purchases",
            onPressed: () => unawaited(this.apple.restore()),
            small: true,
            busy: this.apple.restoring,
          ),
          if (said != null)
            Semantics(
              liveRegion: true,
              child: Balanced(
                child: Text(
                  said.line,
                  style: context.fonts.fontUI.copyWith(
                    color: said.bad ? p.error : p.fgSecondary,
                    fontSize: Fonts.size200,
                    height: 1.4,
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

/// "Manage", which opens Apple's subscriptions: its sheet in the iOS app,
/// else its page.
class _Manage extends StatelessWidget {
  const _Manage({required this.store});

  final ClientStore store;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: Space.s100),
    child: Align(
      alignment: Alignment.centerLeft,
      child: CreditButton(
        label: "Manage",
        onPressed: () => unawaited(manageAtApple(this.store)),
        small: true,
      ),
    ),
  );
}

/// The offer above Chats while the plan can't run: its heading, which says what
/// to do where the app takes payment, then the plan as the Plan panel shows
/// it, whose chooser pays by card or wallet alike. Nothing while the account
/// has its plan, or its credit is unread.
class PlanWelcome extends StatelessWidget {
  const PlanWelcome({super.key, required this.store, this.centered = false});

  final ClientStore store;

  /// Its heading centered, as on the new chat.
  final bool centered;

  @override
  Widget build(BuildContext context) => ShowFocus(
    child: ListenableBuilder(
      listenable: Listenable.merge([this.store.credits, this.store.homes]),
      builder: (context, _) {
        final p = LxPalette.of(context);
        final credits = this.store.readCredit;
        final at = standing(credits);
        if (credits == null ||
            !(at == Standing.start || at == Standing.comeBack)) {
          return const SizedBox.shrink();
        }
        // That the new chat's home's computer was deleted, in place of the
        // empty chat's lead.
        final home = this.store.selectedHome;
        final lead = home == null ? null : computerDeleted(home);
        final textAlign = this.centered ? TextAlign.center : TextAlign.start;
        return Column(
          crossAxisAlignment: this.centered
              ? CrossAxisAlignment.center
              : CrossAxisAlignment.start,
          children: [
            Semantics(
              header: true,
              child: Text(
                switch (at) {
                  // The credit line says there is none.
                  Standing.start when !sells(credits.offer) => "Plan",
                  Standing.start => "Start your plan",
                  _ => "Your plan has lapsed",
                },
                textAlign: textAlign,
                style: context.fonts.fontHeadline.copyWith(
                  color: p.foreground,
                  fontSize: Fonts.size600,
                ),
              ),
            ),
            if (lead != null) ...[
              const SizedBox(height: Space.s200),
              Balanced(
                child: Text(
                  lead,
                  textAlign: textAlign,
                  style: context.fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    height: 1.4,
                  ),
                ),
              ),
            ],
            const SizedBox(height: Space.s400),
            Container(
              width: double.infinity,
              padding: const EdgeInsets.symmetric(vertical: Space.s400),
              decoration: BoxDecoration(
                color: p.surface,
                borderRadius: BorderRadius.circular(LxRadius.r300),
                border: Border.all(color: p.border),
              ),
              child: PlanPanel(
                store: this.store,
                credits: credits,
                full: false,
              ),
            ),
          ],
        );
      },
    ),
  );
}
