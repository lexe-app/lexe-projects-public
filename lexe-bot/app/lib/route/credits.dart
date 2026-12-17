// The credit page: the account's plan and this week's allowance, its
// credits, its Bitcoin wallet, the models' prices, and its history, newest
// first, read a page at a time. Payments by card go through Stripe's page, in
// the system browser. Where the app takes no payment, as on iOS, it says
// where to pay instead.

import 'dart:async' show StreamSubscription, Timer, unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AllowanceView,
        ChargingPaymentState,
        CheckPaymentIntent,
        CompletingConnectState,
        ConnectLexeIntent,
        ConnectNwcIntent,
        ConnectView,
        ConnectedConnectState,
        CreditEntryView,
        CreditHistoryView,
        CreditsView,
        DisconnectWalletIntent,
        DismissConnectIntent,
        DismissPaymentIntent,
        ExpiredConnectState,
        ExpiredPaymentState,
        FailedConnectState,
        FailedPaymentState,
        FailedPortalView,
        HomeKind,
        Intent,
        InvoicePaymentState,
        MoreCreditsIntent,
        NwcWallet,
        OfferView,
        OpenConnectState,
        OpenCreditsIntent,
        OpenPortalIntent,
        PaidPaymentState,
        PasteWalletIntent,
        PastedConnectBy,
        PayMethod,
        PaymentPurpose,
        PaymentView,
        PlanAction,
        PlanCheckoutIntent,
        PlanRenewal,
        PlanState,
        PlanView,
        PortalView,
        ReadyPaymentState,
        ReadyPortalView,
        RefreshCreditsIntent,
        RejectedConnectState,
        SetRenewalIntent,
        StartingConnectState,
        StartingPaymentState,
        StartingPortalView,
        TopUpIntent,
        UnconfirmedPaymentState,
        WalletView,
        topUpCreditWords;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/gestures.dart' show TapGestureRecognizer;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/credits.dart'
    show
        HistoryShown,
        PlanOffer,
        Summary,
        SummaryLeft,
        SummaryOut,
        allowanceLine,
        allowed,
        centsOf,
        connectAgain,
        connectHint,
        creditWorth,
        disconnectNote,
        entryAmount,
        entryLabel,
        entryWhen,
        expiredLine,
        expiryLine,
        firstEntries,
        kindsNote,
        nwcName,
        offeredWallets,
        offersConnect,
        onStripe,
        onWebLine,
        openFlow,
        paidWords,
        pasteHint,
        paymentFor,
        planBlock,
        planFirst,
        planWanted,
        satsWords,
        showsWallet,
        startingDollars,
        stripeLink,
        stripeUrl,
        timeLeft,
        topUpLabel,
        walletLines;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/models.dart' show hasPrices;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/storefront.dart' as storefront;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        Balanced,
        SectionLabel,
        Spinner,
        UsageBar,
        copyText,
        openPage,
        takesPayment;
import 'package:lexe_bot/widget/homes.dart' show computerDeleted;
import 'package:lexe_bot/widget/markdown.dart' show openLink;
import 'package:lexe_bot/widget/models.dart' show ModelPrices;
import 'package:lexe_bot/widget/qr.dart' show QrCode;

/// Opens the credit page: a page on a phone, a dialog on a wide screen.
Future<void> openCredits(BuildContext context, ClientStore store) => openPage(
  context,
  (inDialog) => CreditsPage(store: store, inDialog: inDialog),
);

class CreditsPage extends StatefulWidget {
  const CreditsPage({super.key, required this.store, this.inDialog = false});

  final ClientStore store;

  /// Shown in a dialog, which closes, rather than a page, which goes back.
  final bool inDialog;

  @override
  State<CreditsPage> createState() => _CreditsPageState();
}

class _CreditsPageState extends State<CreditsPage>
    with _PaysOnStripe<CreditsPage> {
  /// The read asked for last, which shows busy while it runs: the next
  /// page, or the first, as the page opens or on "Refresh".
  bool more = false;

  /// Whether "Load more" was pressed, so that every entry read shows.
  bool expanded = false;

  /// The plan's section, which "Added credits" leads to.
  final GlobalKey plan = GlobalKey();

  @override
  ClientStore get store => this.widget.store;

  /// As the history's first page said it, or the account since.
  @override
  CreditsView? get credits =>
      this.store.creditHistory.value?.credits ?? this.store.credits.value;

  @override
  void initState() {
    super.initState();
    this.store.dispatch(const OpenCreditsIntent());
  }

  /// Reads the next page, or the first again, unless one is on its way.
  void read({required bool more}) {
    final store = this.widget.store;
    if (store.creditHistory.value?.loading ?? false) return;
    this.setState(() => this.more = more);
    store.dispatch(
      more ? const MoreCreditsIntent() : const RefreshCreditsIntent(),
    );
  }

  /// Brings the plan's section to the top of the page. It is built, as it is
  /// right above what asks for it.
  void showPlan() {
    final plan = this.plan.currentContext;
    if (plan == null) return;
    unawaited(
      Scrollable.ensureVisible(
        plan,
        duration: const Duration(milliseconds: 250),
      ),
    );
  }

  /// The history: its heading with "Refresh", then its first few rows, or
  /// what stands in their place, and "Load more" at their end, which shows
  /// the rest read and then reads on; each a child of the page's list.
  List<Widget> history(CreditHistoryView? history) {
    final shown = HistoryShown.of(history);
    final loading = history?.loading ?? false;
    final error = history?.error;
    // The next page failed, which the button at the end reads again.
    final moreFailed = error != null && this.more;
    // Entries were read that don't show yet.
    final folded =
        !this.expanded && (history?.entries.length ?? 0) > firstEntries;
    void refresh() => this.read(more: false);
    return [
      SectionLabel(
        "HISTORY",
        trailing: shown == HistoryShown.entries
            ? _SmallButton(
                label: "Refresh",
                busy: loading && !this.more,
                onPressed: refresh,
              )
            : null,
      ),
      _Note(kindsNote(this.credits?.offer.searchPrice)),
      if (history == null || shown != HistoryShown.entries)
        switch (shown) {
          HistoryShown.failed => _Callout(
            message: error!.message,
            action: _SmallButton(label: "Try again", onPressed: refresh),
          ),
          HistoryShown.empty => const _Quiet("No charges or payments yet"),
          _ => const _Skeleton(),
        }
      else ...[
        if (error != null && !this.more)
          _Callout(
            message: error.message,
            action: _SmallButton(label: "Try again", onPressed: refresh),
          ),
        for (final entry
            in folded ? history.entries.take(firstEntries) : history.entries)
          _EntryRow(entry: entry),
        if (moreFailed) _Callout(message: error.message),
        if (folded || history.more || moreFailed)
          Padding(
            padding: const EdgeInsets.all(Space.s400),
            child: Center(
              child: _SmallButton(
                label: moreFailed ? "Try again" : "Load more",
                busy: loading && this.more,
                onPressed: folded
                    ? () => this.setState(() => this.expanded = true)
                    : () => this.read(more: true),
              ),
            ),
          ),
      ],
    ];
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    final background = this.widget.inDialog ? p.surface : p.background;
    return Scaffold(
      backgroundColor: background,
      appBar: AppBar(
        backgroundColor: background,
        title: const Text("Credits"),
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: "Close",
          onPressed: () => Navigator.of(context).pop(),
          icon: Icon(this.widget.inDialog ? LxIcons.close : LxIcons.back),
        ),
      ),
      body: ListenableBuilder(
        listenable: Listenable.merge([
          store.credits,
          store.creditHistory,
          store.models,
        ]),
        builder: (context, _) {
          final history = store.creditHistory.value;
          final credits = this.credits;
          return ListView(
            padding: const EdgeInsets.only(bottom: Space.s600),
            children: [
              if (credits != null) _Summary(credits: credits),
              const SectionLabel("ADDED CREDITS"),
              _Balance(credits: credits),
              if (credits != null) ...[
                _TopUp(
                  credits: credits,
                  pay: this.pay,
                  showPlan: this.showPlan,
                  paymentPanel: this.paymentPanel,
                  web: store.server.web,
                ),
                Column(
                  key: this.plan,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    const SectionLabel("PLAN"),
                    // Apart from its label, as each child of the list is.
                    Semantics(
                      container: true,
                      child: _Plan(
                        credits: credits,
                        pay: this.pay,
                        dispatch: store.dispatch,
                        paymentPanel: this.paymentPanel,
                        resumeRefused: store.resumeRefused,
                        web: store.server.web,
                      ),
                    ),
                  ],
                ),
              ],
              if (credits != null && showsWallet(credits)) ...[
                const SectionLabel("BITCOIN WALLET"),
                WalletCard(credits: credits, dispatch: store.dispatch),
              ],
              if (store.models.value case final models
                  when hasPrices(models)) ...[
                const SectionLabel("MODEL PRICES"),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: Space.s400),
                  child: ModelPrices(models: models),
                ),
              ],
              ...this.history(history),
            ],
          );
        },
      ),
    );
  }
}

/// Pays as a tap here asks, and opens the page on Stripe that a payment
/// needs in the system browser once its URL comes.
mixin _PaysOnStripe<T extends StatefulWidget> on State<T> {
  ClientStore get store;

  /// The credit this page shows.
  CreditsView? get credits;

  /// A tap here asked for a page on Stripe, which opens once it comes.
  bool asked = false;

  /// The top-up asked for last, which "Try again" asks for again.
  TopUpIntent? lastTopUp;

  @override
  void initState() {
    super.initState();
    this.store.credits.addListener(this.openStripe);
    this.store.creditHistory.addListener(this.openStripe);
  }

  @override
  void dispose() {
    this.store.credits.removeListener(this.openStripe);
    this.store.creditHistory.removeListener(this.openStripe);
    super.dispose();
  }

  /// Asks for `intent`'s payment, whose page on Stripe, if it has one,
  /// opens once it comes.
  void pay(Intent intent) {
    if (intent is TopUpIntent) this.lastTopUp = intent;
    this.asked = true;
    this.store.dispatch(intent);
  }

  /// Opens the page a tap here asked for in the system browser, once its
  /// URL comes.
  void openStripe() {
    final credits = this.credits;
    if (!this.asked || credits == null) return;
    if (stripeUrl(credits) case final url?) {
      this.asked = false;
      unawaited(openLink(url));
    }
  }

  /// The panel of `payment`, or the portal, in its button's place.
  Widget paymentPanel(PaymentView? payment, PortalView? portal) {
    final Intent? again = switch (payment) {
      PaymentView(purpose: PaymentPurpose.plan, :final method) =>
        PlanCheckoutIntent(method: method),
      PaymentView(purpose: PaymentPurpose.topUp) => this.lastTopUp,
      // A card saved alone, which this app never asks.
      PaymentView(purpose: PaymentPurpose.card) => null,
      null => const OpenPortalIntent(),
    };
    return _PaymentPanel(
      payment: payment,
      portal: portal,
      again: again != null ? () => this.pay(again) : null,
      dispatch: this.store.dispatch,
    );
  }
}

/// The plan, where an account that can't run for want of one would write:
/// a heading, which says what it must do where the app takes payment, and
/// the plan's card as the credit page shows it. To pay in bitcoin, a wallet
/// is connected in the card's place, then pays for the plan. Nothing while
/// the account has a plan, or its credit is unread.
class PlanPrompt extends StatefulWidget {
  const PlanPrompt({super.key, required this.store, this.centered = false});

  final ClientStore store;

  /// Its heading and its link centered, as on the new chat.
  final bool centered;

  @override
  State<PlanPrompt> createState() => _PlanPromptState();
}

class _PlanPromptState extends State<PlanPrompt>
    with _PaysOnStripe<PlanPrompt> {
  @override
  ClientStore get store => this.widget.store;

  @override
  CreditsView? get credits => this.store.readCredit;

  /// The user asked to pay in bitcoin.
  bool bitcoin = false;

  /// Shows the other way to pay than the one shown, by wallet if `byWallet`,
  /// ending a connection's flow left for the card.
  void switchWay(CreditsView credits, {required bool byWallet}) {
    this.setState(() => this.bitcoin = !byWallet);
    if (this.bitcoin || credits.connect == null) return;
    this.store.dispatch(const DismissConnectIntent());
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final centered = this.widget.centered;
    final textAlign = centered ? TextAlign.center : TextAlign.start;
    return ListenableBuilder(
      listenable: Listenable.merge([this.store.credits, this.store.homes]),
      builder: (context, _) {
        final credits = this.credits;
        final action = planWanted(credits);
        if (credits == null || action == null) return const SizedBox.shrink();
        final cloud = this.store.homes.value
            .where((home) => home.kind == HomeKind.cloud)
            .firstOrNull;
        final lead = cloud == null ? null : computerDeleted(cloud);
        final connects = offersConnect(credits);
        // A wallet may pay, once connected if `connects`.
        final byWallet =
            this.bitcoin &&
            (connects || credits.can.planBy.contains(PayMethod.wallet));
        return Column(
          crossAxisAlignment: centered
              ? CrossAxisAlignment.center
              : CrossAxisAlignment.start,
          children: [
            Semantics(
              header: true,
              child: Text(
                switch (action) {
                  // The credit line says there is none.
                  PlanAction.start when !takesPayment => "Plan",
                  PlanAction.start => "Start your plan",
                  _ => "Your plan has lapsed",
                },
                textAlign: textAlign,
                style: Fonts.fontHeadline.copyWith(
                  color: p.foreground,
                  fontSize: Fonts.size600,
                ),
              ),
            ),
            if (lead != null) ...[
              const SizedBox(height: Space.s200),
              Text(
                lead,
                textAlign: textAlign,
                style: Fonts.fontUI.copyWith(color: p.fgSecondary, height: 1.4),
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
              child: byWallet && connects
                  ? WalletCard(credits: credits, dispatch: this.store.dispatch)
                  : _Plan(
                      credits: credits,
                      pay: this.pay,
                      dispatch: this.store.dispatch,
                      paymentPanel: this.paymentPanel,
                      resumeRefused: this.store.resumeRefused,
                      web: this.store.server.web,
                      by: byWallet ? PayMethod.wallet : null,
                    ),
            ),
            // One button, so that focus stays on it as the cards change.
            if (byWallet || (connects && !onStripe(credits))) ...[
              const SizedBox(height: Space.s200),
              TextButton(
                onPressed: () => this.switchWay(credits, byWallet: byWallet),
                style: TextButton.styleFrom(foregroundColor: p.fgSecondary),
                child: Text(
                  byWallet ? "Pay by card instead" : "Pay with Bitcoin instead",
                ),
              ),
            ],
          ],
        );
      },
    );
  }
}

/// The plan: where it stands, what the user may do about it, and, while it
/// is active, this week's allowance, as a bar and a reset time.
class _Plan extends StatefulWidget {
  const _Plan({
    required this.credits,
    required this.pay,
    required this.dispatch,
    required this.paymentPanel,
    required this.resumeRefused,
    required this.web,
    this.by,
  });

  final CreditsView credits;
  final ValueChanged<Intent> pay;
  final ValueChanged<Intent> dispatch;
  final Widget Function(PaymentView? payment, PortalView? portal) paymentPanel;

  /// The store's [ClientStore.resumeRefused].
  final Stream<void> resumeRefused;

  /// The web app's origin, where the plan is bought if not here.
  final String web;

  /// Offers only to pay by this, rather than each way there is.
  final PayMethod? by;

  @override
  State<_Plan> createState() => _PlanState();
}

class _PlanState extends State<_Plan> {
  /// Resuming the renewal found nothing to renew it.
  bool refused = false;

  late final StreamSubscription<void> refusals;

  @override
  void initState() {
    super.initState();
    this.refusals = this.widget.resumeRefused.listen(
      (_) => this.setState(() => this.refused = true),
    );
  }

  @override
  void didUpdateWidget(_Plan old) {
    super.didUpdateWidget(old);
    // The plan read again after a refusal has no renewal. One that shows
    // again means a card or a wallet can renew it now, or that it renews.
    final renewal = this.widget.credits.plan?.renewal;
    if (renewal != null && renewal != old.credits.plan?.renewal) {
      this.refused = false;
    }
  }

  @override
  void dispose() {
    this.refusals.cancel().ignore();
    super.dispose();
  }

  /// Sends a button's `intent`: a payment by `pay`, and a renewal stopped
  /// once the user confirms.
  Future<void> tap(BuildContext context, Intent intent) async {
    switch (intent) {
      case SetRenewalIntent(renews: false):
        final plan = this.widget.credits.plan!;
        if (await _confirmStopRenewal(context, plan)) {
          this.widget.dispatch(intent);
        }
      case SetRenewalIntent():
        this.widget.dispatch(intent);
      default:
        this.widget.pay(intent);
    }
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final credits = this.widget.credits;
    final (:lines, :offer, buttons: offered, :onWeb) = planBlock(credits);
    // Refused, the way to renew is a payment, not the renewal's control,
    // until the plan renews.
    final refused = this.refused && credits.plan?.renewal != PlanRenewal.renews;
    final by = this.widget.by;
    final buttons = [
      for (final button in offered)
        if (switch (button.intent) {
          SetRenewalIntent() => !refused,
          PlanCheckoutIntent(:final method) => by == null || method == by,
          _ => by == null,
        })
          button,
    ];
    final payment = paymentFor(credits, PaymentPurpose.plan);
    final plan = credits.plan;
    final allowance = plan?.state == PlanState.active ? plan?.allowance : null;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.s400),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final line in lines)
            Padding(
              padding: const EdgeInsets.only(bottom: Space.s200),
              child: Text(line, style: Fonts.fontUI.copyWith(height: 1.4)),
            ),
          if (offer != null) _Offer(offer: offer),
          if (refused)
            const Padding(
              padding: EdgeInsets.only(bottom: Space.s200),
              child: _Callout(
                message:
                    "Nothing can renew the plan now. To keep it, set up a way "
                    "to pay below.",
                inset: false,
                warn: true,
              ),
            ),
          if (payment != null || credits.portal != null)
            this.widget.paymentPanel(payment, credits.portal)
          else ...[
            // The offer's buttons go across the card, the first filled.
            if (offer != null)
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: Space.s200,
                children: [
                  for (final (i, (:label, :intent, note: _)) in buttons.indexed)
                    if (i == 0)
                      FilledButton(
                        onPressed: () => this.tap(context, intent),
                        style: FilledButton.styleFrom(
                          minimumSize: const Size(0, 44),
                        ),
                        child: Text(label),
                      )
                    else
                      OutlinedButton(
                        onPressed: () => this.tap(context, intent),
                        style: OutlinedButton.styleFrom(
                          minimumSize: const Size(0, 44),
                        ),
                        child: Text(label),
                      ),
                ],
              )
            else
              Wrap(
                spacing: Space.s200,
                runSpacing: Space.s200,
                children: [
                  for (final (:label, :intent, note: _) in buttons)
                    // Stopping the renewal is rarely wanted, so plain.
                    if (intent case SetRenewalIntent(renews: false))
                      TextButton(
                        onPressed: () => this.tap(context, intent),
                        style: TextButton.styleFrom(
                          minimumSize: const Size(0, 40),
                        ),
                        child: Text(label),
                      )
                    else
                      OutlinedButton(
                        onPressed: () => this.tap(context, intent),
                        style: OutlinedButton.styleFrom(
                          minimumSize: const Size(0, 40),
                        ),
                        child: Text(label),
                      ),
                ],
              ),
            for (final (label: _, intent: _, :note) in buttons)
              if (note != null)
                Padding(
                  padding: const EdgeInsets.only(top: Space.s200),
                  child: Text(
                    note,
                    style: Fonts.fontUI.copyWith(
                      color: p.fgSecondary,
                      fontSize: Fonts.size200,
                    ),
                  ),
                ),
            if (onWeb)
              _OnTheWeb(
                purpose: PaymentPurpose.plan,
                offer: credits.offer,
                web: this.widget.web,
              ),
          ],
          if (allowance != null) _Allowance(allowance: allowance),
        ],
      ),
    );
  }
}

/// The plan on offer: its price, large, with what that covers beside it,
/// what is paid after, then under a rule what the plan includes.
class _Offer extends StatelessWidget {
  const _Offer({required this.offer});

  final PlanOffer offer;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final (:price, :covers, :after, :includes) = this.offer;
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.s400),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // One text, so that a screen reader says it as one: "$25 a month".
          Text.rich(
            TextSpan(
              children: [
                TextSpan(
                  text: price,
                  style: const TextStyle(
                    fontSize: Fonts.size800,
                    height: 1.15,
                    letterSpacing: -1.0,
                    fontVariations: [Fonts.weightSemiBold],
                  ),
                ),
                TextSpan(text: " $covers"),
              ],
            ),
            style: Fonts.fontUI.copyWith(
              color: p.foreground,
              fontSize: Fonts.size400,
            ),
          ),
          if (after != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s100),
              child: Text(
                after,
                style: Fonts.fontUI.copyWith(
                  color: p.fgSecondary,
                  fontSize: Fonts.size200,
                ),
              ),
            ),
          Padding(
            padding: const EdgeInsets.symmetric(vertical: Space.s400),
            child: Divider(height: 1, thickness: 1, color: p.border),
          ),
          _Checks(lines: includes, spacing: Space.s300),
        ],
      ),
    );
  }
}

/// Lines, each with a check mark that a screen reader leaves out.
class _Checks extends StatelessWidget {
  const _Checks({required this.lines, required this.spacing});

  final List<String> lines;
  final double spacing;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final line = Fonts.fontUI.copyWith(color: p.foreground, height: 1.4);
    // A check mark is centered on its line's first row, should it wrap.
    final row =
        MediaQuery.textScalerOf(context).scale(line.fontSize!) * line.height!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: this.spacing,
      children: [
        for (final text in this.lines)
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SizedBox(
                height: row,
                child: Icon(LxIcons.check, size: 18, color: p.success),
              ),
              const SizedBox(width: Space.s300),
              Expanded(child: Text(text, style: line)),
            ],
          ),
      ],
    );
  }
}

/// Asks to be sure the plan should stop renewing, saying until when it
/// runs. True once confirmed.
Future<bool> _confirmStopRenewal(BuildContext context, PlanView plan) async {
  final p = LxPalette.of(context);
  final until = date_format.formatDay(plan.paidUntil * 1000);
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text("Stop renewal?"),
      content: SizedBox(
        width: 380,
        child: Text(
          "The plan runs until $until, then ends.",
          style: Fonts.fontUI.copyWith(color: p.fgSecondary, height: 1.4),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: const Text("Cancel"),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          style: FilledButton.styleFrom(minimumSize: const Size(96, 44)),
          child: const Text("Stop renewal"),
        ),
      ],
    ),
  );
  return confirmed ?? false;
}

/// This week's allowance: a bar filled to the share used, in the warning
/// color once it is used up, and when it resets.
class _Allowance extends StatelessWidget {
  const _Allowance({required this.allowance});

  final AllowanceView allowance;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final allowance = this.allowance;
    const label = "This week's allowance";
    final small = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
    );
    return Padding(
      padding: const EdgeInsets.only(top: Space.s400),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(label, style: small),
          const SizedBox(height: Space.s200),
          UsageBar(
            value: allowance.percentUsed / 100,
            label: label,
            warn: allowance.usedUp,
          ),
          const SizedBox(height: Space.s200),
          Text(allowanceLine(allowance), style: small),
        ],
      ),
    );
  }
}

/// A payment in its button's place, as it goes, of which only the server's
/// word marks it paid: by card, Stripe's page, opening, open, then paid,
/// failed or expired; by wallet, its charge, which may go unanswered; by
/// invoice, the invoice to pay until it expires. Or the portal's page, for
/// the card and the renewal.
class _PaymentPanel extends StatelessWidget {
  const _PaymentPanel({
    required this.payment,
    required this.portal,
    required this.again,
    required this.dispatch,
  });

  final PaymentView? payment;
  final PortalView? portal;

  /// "Try again", if this page knows what to ask for again.
  final VoidCallback? again;
  final ValueChanged<Intent> dispatch;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final payment = this.payment;
    void dismiss() => this.dispatch(const DismissPaymentIntent());
    final small = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
    );
    final orAgain = [
      if (this.again case final again?)
        _SmallButton(label: "Try again", onPressed: again),
      _SmallButton(label: "Close", onPressed: dismiss),
    ];
    final (Widget said, List<Widget> buttons) = switch (payment?.state ??
        this.portal) {
      StartingPaymentState() || StartingPortalView() => (
        const Row(
          children: [
            Spinner(),
            SizedBox(width: Space.s200),
            Text("Opening Stripe…"),
          ],
        ),
        const <Widget>[],
      ),
      // The link across, then the wait on one side, and what may be done
      // about it on the other, or on the next line where there is no room.
      ReadyPaymentState(:final url) => (
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Space.s300,
          children: [
            FilledButton(
              onPressed: () => unawaited(openLink(url)),
              style: FilledButton.styleFrom(minimumSize: const Size(0, 44)),
              child: Text(stripeLink(payment)),
            ),
            Wrap(
              alignment: WrapAlignment.spaceBetween,
              crossAxisAlignment: WrapCrossAlignment.center,
              spacing: Space.s200,
              runSpacing: Space.s200,
              children: [
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    const Spinner(),
                    const SizedBox(width: Space.s200),
                    Flexible(child: Text("Waiting for Stripe…", style: small)),
                  ],
                ),
                Wrap(
                  spacing: Space.s200,
                  runSpacing: Space.s200,
                  children: [
                    _SmallButton(
                      label: "Check for updates",
                      onPressed: () =>
                          this.dispatch(const CheckPaymentIntent()),
                    ),
                    _SmallButton(
                      label: "Cancel",
                      onPressed: dismiss,
                      quiet: true,
                    ),
                  ],
                ),
              ],
            ),
          ],
        ),
        const <Widget>[],
      ),
      ReadyPortalView(:final url) => (
        FilledButton(
          onPressed: () => unawaited(openLink(url)),
          style: FilledButton.styleFrom(minimumSize: const Size(0, 40)),
          child: Text(stripeLink(null)),
        ),
        [_SmallButton(label: "Close", onPressed: dismiss)],
      ),
      ChargingPaymentState() => (
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Row(
              children: [
                Spinner(),
                SizedBox(width: Space.s200),
                Text("Charging your wallet…"),
              ],
            ),
            if (payment!.sats case final sats?)
              Padding(
                padding: const EdgeInsets.only(top: Space.s100),
                child: Text(satsWords(sats)),
              ),
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Text(
                "This updates when the wallet answers.",
                style: small,
              ),
            ),
          ],
        ),
        const <Widget>[],
      ),
      UnconfirmedPaymentState(:final cantCheck) => (
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              "lexe.bot didn't answer, so this charge may or may not have "
              "gone through. Checking again never charges twice.",
              style: Fonts.fontUI.copyWith(height: 1.4),
            ),
            if (cantCheck)
              Padding(
                padding: const EdgeInsets.only(top: Space.s200),
                child: Text(
                  "This stays until your credit can be read again.",
                  style: small,
                ),
              ),
          ],
        ),
        [
          _SmallButton(
            label: "Check again",
            onPressed: () => this.dispatch(const CheckPaymentIntent()),
          ),
          _SmallButton(label: "Close", onPressed: dismiss),
        ],
      ),
      InvoicePaymentState(:final invoice, :final sats, :final expiresAt) => (
        // Centered across the card, as a code to scan.
        SizedBox(
          width: double.infinity,
          child: Column(
            children: [
              QrCode(data: invoice),
              const SizedBox(height: Space.s200),
              Text(
                "${satsWords(sats)} (${payment!.price})",
                textAlign: TextAlign.center,
                style: Fonts.fontUI.copyWith(
                  fontVariations: [Fonts.weightMedium],
                ),
              ),
              const SizedBox(height: Space.s100),
              const Text(
                "Pay this from any Lightning wallet.",
                textAlign: TextAlign.center,
              ),
              const SizedBox(height: Space.s100),
              _Countdown(
                builder: (now) => Text(
                  "Expires in ${timeLeft(expiresAt, now: now)}",
                  textAlign: TextAlign.center,
                  style: Fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    fontFeatures: [Fonts.featTabularNumbers],
                  ),
                ),
              ),
              const SizedBox(height: Space.s200),
              Wrap(
                alignment: WrapAlignment.center,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: Space.s200,
                runSpacing: Space.s200,
                children: [
                  Builder(
                    builder: (context) => _SmallButton(
                      label: "Copy invoice",
                      onPressed: () => unawaited(
                        copyText(context, invoice, what: "Invoice"),
                      ),
                    ),
                  ),
                  FilledButton(
                    onPressed: () => unawaited(openLink("lightning:$invoice")),
                    style: FilledButton.styleFrom(
                      minimumSize: const Size(0, 40),
                    ),
                    child: const Text("Open in wallet"),
                  ),
                  _SmallButton(label: "Close", onPressed: dismiss),
                ],
              ),
            ],
          ),
        ),
        const <Widget>[],
      ),
      PaidPaymentState() => (
        Text(paidWords(payment!)),
        [_SmallButton(label: "Done", onPressed: dismiss)],
      ),
      FailedPaymentState(:final error) || FailedPortalView(:final error) => (
        _Callout(message: error.message, inset: false),
        orAgain,
      ),
      ExpiredPaymentState() when payment!.method == PayMethod.invoice => (
        Text(expiredLine(payment)),
        [
          if (this.again case final again?)
            _SmallButton(label: "New invoice", onPressed: again),
          _SmallButton(label: "Close", onPressed: dismiss),
        ],
      ),
      ExpiredPaymentState() => (Text(expiredLine(payment!)), orAgain),
      _ => (const SizedBox.shrink(), const <Widget>[]),
    };
    return Semantics(
      liveRegion: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          said,
          if (buttons.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: Wrap(
                spacing: Space.s200,
                runSpacing: Space.s200,
                children: buttons,
              ),
            ),
        ],
      ),
    );
  }
}

/// What `builder` makes of the time, built again each second, as for how
/// long something has left.
class _Countdown extends StatefulWidget {
  const _Countdown({required this.builder});

  final Widget Function(DateTime now) builder;

  @override
  State<_Countdown> createState() => _CountdownState();
}

class _CountdownState extends State<_Countdown> {
  late final Timer tick;

  @override
  void initState() {
    super.initState();
    this.tick = Timer.periodic(
      const Duration(seconds: 1),
      (_) => this.setState(() {}),
    );
  }

  @override
  void dispose() {
    this.tick.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => this.widget.builder(DateTime.now());
}

/// What the page says first: why the account can spend nothing, or what it
/// may spend and where that comes from; then what a credit is worth.
class _Summary extends StatelessWidget {
  const _Summary({required this.credits});

  final CreditsView credits;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        switch (Summary.of(this.credits)) {
          SummaryOut(:final why) => _Callout(message: why),
          SummaryLeft(:final left, :final from) => Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.s400,
              Space.s400,
              Space.s400,
              0,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  left,
                  style: Fonts.fontUI.copyWith(
                    fontSize: Fonts.size700,
                    fontVariations: [Fonts.weightSemiBold],
                    fontFeatures: [Fonts.featTabularNumbers],
                  ),
                ),
                if (from != null)
                  Text(
                    from,
                    style: Fonts.fontUI.copyWith(color: p.fgSecondary),
                  ),
              ],
            ),
          ),
        },
        _Note(creditWorth()),
      ],
    );
  }
}

/// A small line that says what something on the page means.
class _Note extends StatelessWidget {
  const _Note(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: Space.s400,
      vertical: Space.s200,
    ),
    child: Text(
      this.text,
      style: Fonts.fontUI.copyWith(
        color: LxPalette.of(context).fgTertiary,
        fontSize: Fonts.size200,
        height: 1.4,
      ),
    ),
  );
}

/// The credits, in the error color while the account is out for want of
/// them, or a quiet placeholder until they are read.
class _Balance extends StatelessWidget {
  const _Balance({required this.credits});

  final CreditsView? credits;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final credits = this.credits;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.s400),
      child: credits == null
          ? _Bar(width: 120, height: 20, color: p.sunken)
          : Text(
              credits.balance,
              style: Fonts.fontUI.copyWith(
                color: credits.outOfCredit && credits.balanceMicro <= 0
                    ? p.error
                    : null,
                fontFeatures: [Fonts.featTabularNumbers],
              ),
            ),
    );
  }
}

/// Adding credits, while the plan is active: a top-up's panel, or "Add
/// credits", which opens a small form for the amount. Without it, what
/// credits are for, and a link to the plan.
class _TopUp extends StatefulWidget {
  const _TopUp({
    required this.credits,
    required this.pay,
    required this.showPlan,
    required this.paymentPanel,
    required this.web,
  });

  final CreditsView credits;
  final ValueChanged<Intent> pay;
  final VoidCallback showPlan;
  final Widget Function(PaymentView? payment, PortalView? portal) paymentPanel;

  /// The web app's origin, where credits are bought if not here.
  final String web;

  @override
  State<_TopUp> createState() => _TopUpState();
}

class _TopUpState extends State<_TopUp> {
  /// Whether the form shows.
  bool adding = false;

  /// The amount typed, in dollars.
  final TextEditingController dollars = TextEditingController();

  late final TapGestureRecognizer toPlan = TapGestureRecognizer()
    ..onTap = () => this.widget.showPlan();

  @override
  void dispose() {
    this.dollars.dispose();
    this.toPlan.dispose();
    super.dispose();
  }

  void add() => this.setState(() {
    this.dollars.text = startingDollars(this.widget.credits.offer);
    this.adding = true;
  });

  void submit(int cents, PayMethod method) {
    this.widget.pay(TopUpIntent(cents: cents, method: method));
    this.setState(() => this.adding = false);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final credits = this.widget.credits;
    final payment = paymentFor(credits, PaymentPurpose.topUp);
    return Padding(
      padding: const EdgeInsets.fromLTRB(Space.s400, Space.s300, Space.s400, 0),
      child: switch ((payment, credits.can.topUpBy.isNotEmpty)) {
        (final payment?, _) => this.widget.paymentPanel(payment, null),
        (null, false) => Text.rich(
          TextSpan(
            text:
                "Credits are used to pay for chatting and your cloud "
                "computer.",
            children: [
              if (planFirst(credits) case (:final link, :final rest)) ...[
                const TextSpan(text: " "),
                TextSpan(
                  text: link,
                  style: TextStyle(
                    color: p.link,
                    decoration: TextDecoration.underline,
                    decorationColor: p.link.withValues(alpha: 0.5),
                  ),
                  recognizer: this.toPlan,
                  mouseCursor: SystemMouseCursors.click,
                ),
                TextSpan(text: " $rest"),
              ],
            ],
          ),
          style: Fonts.fontUI.copyWith(
            color: p.fgSecondary,
            fontSize: Fonts.size200,
            height: 1.4,
          ),
        ),
        (null, true) when !takesPayment => _OnTheWeb(
          purpose: PaymentPurpose.topUp,
          offer: credits.offer,
          web: this.widget.web,
        ),
        (null, true) when !this.adding => Align(
          alignment: Alignment.centerLeft,
          child: OutlinedButton(
            onPressed: this.add,
            style: OutlinedButton.styleFrom(minimumSize: const Size(0, 40)),
            child: const Text("Add credits"),
          ),
        ),
        (null, true) => ListenableBuilder(
          listenable: this.dollars,
          builder: (context, _) => this.form(context),
        ),
      },
    );
  }

  /// The amount, what it buys, and a button that pays it by each method,
  /// while the offer allows it.
  Widget form(BuildContext context) {
    final offer = this.widget.credits.offer;
    final methods = this.widget.credits.can.topUpBy;
    final cents = switch (centsOf(this.dollars.text)) {
      final cents? when allowed(cents, offer) => cents,
      _ => null,
    };
    // Paying by the first method leads; the others follow it.
    Widget pay(PayMethod method, {required bool first}) {
      final onPressed = cents != null ? () => this.submit(cents, method) : null;
      final label = Text(topUpLabel(method, cents));
      const size = Size(0, 40);
      return first
          ? FilledButton(
              onPressed: onPressed,
              style: FilledButton.styleFrom(minimumSize: size),
              child: label,
            )
          : OutlinedButton(
              onPressed: onPressed,
              style: OutlinedButton.styleFrom(minimumSize: size),
              child: label,
            );
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 240,
          child: TextField(
            controller: this.dollars,
            autofocus: true,
            keyboardType: const TextInputType.numberWithOptions(decimal: true),
            textInputAction: TextInputAction.done,
            onSubmitted: cents != null
                ? (_) => this.submit(cents, methods.first)
                : null,
            decoration: InputDecoration(
              labelText: "Amount",
              prefixText: "\$ ",
              helperText: "From ${offer.topUpMin} to ${offer.topUpMax}",
            ),
          ),
        ),
        const SizedBox(height: Space.s300),
        Semantics(
          liveRegion: true,
          child: Text(
            cents != null ? topUpCreditWords(cents: cents) : "",
            style: Fonts.fontUI.copyWith(fontVariations: [Fonts.weightMedium]),
          ),
        ),
        const SizedBox(height: Space.s300),
        Wrap(
          spacing: Space.s200,
          runSpacing: Space.s200,
          children: [
            for (final (i, method) in methods.indexed)
              pay(method, first: i == 0),
            TextButton(
              onPressed: () => this.setState(() => this.adding = false),
              style: TextButton.styleFrom(minimumSize: const Size(0, 40)),
              child: const Text("Cancel"),
            ),
          ],
        ),
      ],
    );
  }
}

/// What stands in the buttons that pay for `purpose` where the app takes no
/// payment: in the App Store's United States storefront, what the web sells
/// and a link to its credit page in the system browser; anywhere else, as in
/// the builds for Google Play and the Mac App Store, a line alone. Nothing
/// until the storefront, read on iOS as this is first drawn, answers.
class _OnTheWeb extends StatefulWidget {
  const _OnTheWeb({
    required this.purpose,
    required this.offer,
    required this.web,
  });

  final PaymentPurpose purpose;
  final OfferView offer;

  /// The web app's origin.
  final String web;

  @override
  State<_OnTheWeb> createState() => _OnTheWebState();
}

class _OnTheWebState extends State<_OnTheWeb> {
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
      final web = this.widget.web;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            onWebLine(this.widget.purpose, this.widget.offer, linked: linked),
            style: Fonts.fontUI.copyWith(
              color: LxPalette.of(context).fgSecondary,
              fontSize: Fonts.size200,
              height: 1.4,
            ),
          ),
          if (linked)
            Padding(
              padding: const EdgeInsets.only(top: Space.s200),
              child: OutlinedButton(
                onPressed: () => unawaited(openLink("$web/credits")),
                style: OutlinedButton.styleFrom(minimumSize: const Size(0, 40)),
                child: Text("Open ${Uri.parse(web).authority}"),
              ),
            ),
        ],
      );
    },
  );
}

/// The Bitcoin wallet: the connected one, and while none can pay, the ways
/// to connect one, or the flow that connects it in their place.
class WalletCard extends StatefulWidget {
  const WalletCard({super.key, required this.credits, required this.dispatch});

  final CreditsView credits;
  final ValueChanged<Intent> dispatch;

  @override
  State<WalletCard> createState() => _WalletCardState();
}

class _WalletCardState extends State<WalletCard> {
  /// The wallet whose field for a connection string shows, if any.
  NwcWallet? pasting;

  /// The wallet whose field showed last. A pasted flow doesn't say which
  /// wallet the string came from, so its "Try again" reopens this one.
  NwcWallet? pasted;

  /// Shows `wallet`'s field, or with none, closes it.
  void paste(NwcWallet? wallet) => this.setState(() {
    this.pasting = wallet;
    this.pasted = wallet ?? this.pasted;
  });

  @override
  Widget build(BuildContext context) {
    final credits = this.widget.credits;
    final dispatch = this.widget.dispatch;
    final wallet = credits.wallet;
    final pasted = this.pasted;
    final connect = credits.connect;
    // Connected, the flow shows nothing more: the wallet says it.
    final flow = connect?.state is ConnectedConnectState ? null : connect;
    final offers = flow != null || offersConnect(credits);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Space.s400),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (wallet != null)
            _Wallet(
              wallet: wallet,
              note: disconnectNote(credits),
              onDisconnect: () => dispatch(const DisconnectWalletIntent()),
            ),
          if (offers && wallet != null)
            Padding(
              padding: const EdgeInsets.only(
                top: Space.s500,
                bottom: Space.s200,
              ),
              child: Text(
                "Connect again",
                style: Fonts.fontUI.copyWith(
                  fontVariations: [Fonts.weightSemiBold],
                ),
              ),
            ),
          if (flow != null)
            _Flow(
              connect: flow,
              offer: credits.offer,
              dispatch: dispatch,
              onPasteAgain: pasted == null
                  ? null
                  : () {
                      dispatch(const DismissConnectIntent());
                      this.paste(pasted);
                    },
            )
          else if (offers)
            _Options(
              dispatch: dispatch,
              lead: wallet == null,
              hint: connectHint(credits.offer),
              pasting: this.pasting,
              onPaste: this.paste,
            ),
        ],
      ),
    );
  }
}

/// The connected wallet: its name, kind and standing, and "Disconnect".
class _Wallet extends StatelessWidget {
  const _Wallet({
    required this.wallet,
    required this.note,
    required this.onDisconnect,
  });

  final WalletView wallet;

  /// Beside "Disconnect": what it does to the plan.
  final String? note;
  final VoidCallback onDisconnect;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final small = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          this.wallet.name,
          style: Fonts.fontUI.copyWith(fontVariations: [Fonts.weightSemiBold]),
        ),
        for (final line in walletLines(this.wallet))
          Padding(
            padding: const EdgeInsets.only(top: Space.s100),
            child: Text(line, style: small),
          ),
        const SizedBox(height: Space.s300),
        Wrap(
          spacing: Space.s300,
          runSpacing: Space.s200,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            _SmallButton(label: "Disconnect", onPressed: this.onDisconnect),
            if (this.note case final note?) Text(note, style: small),
          ],
        ),
        Padding(
          padding: const EdgeInsets.only(top: Space.s200),
          child: Text(
            "This deletes lexe.bot's copy of the connection. Revoke it in "
            "your wallet too.",
            style: small.copyWith(color: p.fgTertiary),
          ),
        ),
      ],
    );
  }
}

/// The ways to connect a wallet: Lexe, then the NWC wallets, which either
/// approve a link in their app or make a connection string to paste.
class _Options extends StatelessWidget {
  const _Options({
    required this.dispatch,
    required this.lead,
    required this.hint,
    required this.pasting,
    required this.onPaste,
  });

  final ValueChanged<Intent> dispatch;

  /// Whether to lead with what a wallet is for.
  final bool lead;

  /// Under the wallets: what connecting one doesn't do here, if anything.
  final String? hint;

  /// The wallet whose field for a connection string shows, which `onPaste`
  /// changes.
  final NwcWallet? pasting;
  final ValueChanged<NwcWallet?> onPaste;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final small = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final pasting = this.pasting;

    // The wallet whose field shows is marked as picked.
    Widget option(String label, VoidCallback onPressed, {bool? picked}) =>
        MergeSemantics(
          child: Semantics(
            selected: picked,
            child: OutlinedButton(
              onPressed: onPressed,
              style: OutlinedButton.styleFrom(
                minimumSize: const Size(0, 40),
                side: picked == true
                    ? BorderSide(color: p.foreground, width: 1.5)
                    : null,
              ),
              child: Text(label),
            ),
          ),
        );
    // Connecting another way closes the field.
    void connect(Intent intent) {
      this.onPaste(null);
      this.dispatch(intent);
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (this.lead) ...[
          Text(
            "Connect a Lightning wallet to let lexe.bot charge it.",
            style: Fonts.fontUI.copyWith(height: 1.4),
          ),
          const SizedBox(height: Space.s300),
        ],
        Center(
          child: Balanced(
            child: Wrap(
              alignment: WrapAlignment.center,
              spacing: Space.s200,
              runSpacing: Space.s200,
              children: [
                option("Lexe", () => connect(const ConnectLexeIntent())),
                for (final wallet in offeredWallets)
                  if (pasteHint(wallet) == null)
                    option(
                      nwcName(wallet),
                      () => connect(ConnectNwcIntent(wallet: wallet)),
                    )
                  else
                    option(
                      nwcName(wallet),
                      () => this.onPaste(wallet),
                      picked: wallet == pasting,
                    ),
              ],
            ),
          ),
        ),
        if (pasting != null)
          _Paste(
            // A field of its own for each wallet, so nothing typed for one
            // carries to the next.
            key: ValueKey(pasting),
            wallet: pasting,
            dispatch: this.dispatch,
            onDone: () => this.onPaste(null),
          ),
        if (this.hint case final hint?) ...[
          const SizedBox(height: Space.s300),
          Text(hint, style: small),
        ],
      ],
    );
  }
}

/// A connection string pasted from `wallet`, a spending credential: hidden
/// as it is typed, never suggested or filled in, and sent on, never kept.
class _Paste extends StatefulWidget {
  const _Paste({
    super.key,
    required this.wallet,
    required this.dispatch,
    required this.onDone,
  });

  final NwcWallet wallet;
  final ValueChanged<Intent> dispatch;

  /// Closes the field, sent or not.
  final VoidCallback onDone;

  @override
  State<_Paste> createState() => _PasteState();
}

class _PasteState extends State<_Paste> {
  final TextEditingController uri = TextEditingController();

  @override
  void dispose() {
    this.uri
      ..clear()
      ..dispose();
    super.dispose();
  }

  /// Sends the string, emptying the field before anything else can read it.
  void connect() {
    final uri = this.uri.text.trim();
    this.uri.clear();
    if (uri.isEmpty) return;
    final wallet = this.widget.wallet;
    this.widget.dispatch(PasteWalletIntent(uri: uri, wallet: wallet));
    this.widget.onDone();
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final small = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SizedBox(height: Space.s300),
        if (pasteHint(this.widget.wallet) case final hint?)
          Text(hint, style: small),
        const SizedBox(height: Space.s200),
        SizedBox(
          width: 360,
          child: TextField(
            controller: this.uri,
            autofocus: true,
            obscureText: true,
            autocorrect: false,
            enableSuggestions: false,
            enableIMEPersonalizedLearning: false,
            autofillHints: null,
            keyboardType: TextInputType.visiblePassword,
            textInputAction: TextInputAction.done,
            onSubmitted: (_) => this.connect(),
            decoration: const InputDecoration(
              labelText: "Connection string",
              hintText: "nostr+walletconnect://…",
            ),
          ),
        ),
        const SizedBox(height: Space.s300),
        Wrap(
          spacing: Space.s200,
          runSpacing: Space.s200,
          children: [
            ListenableBuilder(
              listenable: this.uri,
              builder: (context, _) => FilledButton(
                onPressed: this.uri.text.trim().isEmpty ? null : this.connect,
                style: FilledButton.styleFrom(minimumSize: const Size(0, 40)),
                child: const Text("Connect"),
              ),
            ),
            TextButton(
              onPressed: this.widget.onDone,
              style: TextButton.styleFrom(minimumSize: const Size(0, 40)),
              child: const Text("Cancel"),
            ),
          ],
        ),
        const SizedBox(height: Space.s200),
        Text(
          "A connection string lets lexe.bot spend from the wallet. It goes "
          "to lexe.bot and is not kept on this device.",
          style: small,
        ),
      ],
    );
  }
}

/// The flow that connects a wallet, in the options' place: starting, open
/// for approval with its link as a QR code, finishing, or how it ended.
class _Flow extends StatelessWidget {
  const _Flow({
    required this.connect,
    required this.offer,
    required this.dispatch,
    required this.onPasteAgain,
  });

  final ConnectView connect;

  /// The account's offer, which says whether a Lexe wallet connects read
  /// only.
  final OfferView offer;

  final ValueChanged<Intent> dispatch;

  /// Reopens the empty field of the wallet a failed string came from, if
  /// the card knows which.
  final VoidCallback? onPasteAgain;

  /// An open flow, centered: what it asks, its link as a QR code unless the
  /// wallet approves on its page, and when it expires; then under a rule
  /// what approving lets lexe.bot do, and its buttons. Or, for a link it
  /// withholds, why, and "Cancel".
  (Widget, List<Widget>) open(
    BuildContext context,
    String link,
    int expiresAt,
    VoidCallback dismiss,
  ) {
    final p = LxPalette.of(context);
    final cancel = TextButton(
      onPressed: dismiss,
      style: TextButton.styleFrom(minimumSize: const Size(0, 40)),
      child: const Text("Cancel"),
    );
    final flow = openFlow(this.connect.by, link, this.offer);
    if (flow == null) {
      return (
        Text(
          "This connection's link isn't a plain web address, so this app "
          "won't open it.",
          style: Fonts.fontUI.copyWith(height: 1.4),
        ),
        [cancel],
      );
    }
    final (:ask, :page, :grants, :open) = flow;
    final label = Fonts.fontUI.copyWith(fontVariations: [Fonts.weightMedium]);
    return (
      SizedBox(
        width: double.infinity,
        child: Column(
          spacing: Space.s300,
          children: [
            Text(ask, textAlign: TextAlign.center, style: label),
            if (!page) QrCode(data: link),
            // Its own node, apart from the flow's, so that a screen reader
            // isn't told each time it counts down.
            Semantics(
              container: true,
              child: _Countdown(
                builder: (now) => Text(
                  expiryLine(expiresAt, page: page, now: now),
                  textAlign: TextAlign.center,
                  style: Fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    fontSize: Fonts.size200,
                  ),
                ),
              ),
            ),
            Container(
              width: double.infinity,
              padding: const EdgeInsets.only(
                top: Space.s400,
                bottom: Space.s200,
              ),
              decoration: BoxDecoration(
                border: Border(top: BorderSide(color: p.border)),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: Space.s200,
                children: [
                  Text("What you're approving", style: label),
                  _Checks(lines: grants, spacing: Space.s200),
                ],
              ),
            ),
            Wrap(
              alignment: WrapAlignment.center,
              spacing: Space.s200,
              runSpacing: Space.s200,
              children: [
                FilledButton(
                  onPressed: () => unawaited(openLink(link)),
                  style: FilledButton.styleFrom(minimumSize: const Size(0, 40)),
                  child: Text(open),
                ),
                cancel,
              ],
            ),
          ],
        ),
      ),
      const <Widget>[],
    );
  }

  @override
  Widget build(BuildContext context) {
    final by = this.connect.by;
    void dismiss() => this.dispatch(const DismissConnectIntent());
    final VoidCallback? again = switch (connectAgain(by)) {
      final intent? => () => this.dispatch(intent),
      null => by is PastedConnectBy ? this.onPasteAgain : null,
    };
    final ended = [
      if (again != null) _SmallButton(label: "Try again", onPressed: again),
      _SmallButton(label: "Close", onPressed: dismiss),
    ];
    Widget busy(String text) => Row(
      children: [
        const Spinner(),
        const SizedBox(width: Space.s200),
        Text(text),
      ],
    );
    final (Widget said, List<Widget> buttons) = switch (this.connect.state) {
      StartingConnectState() => (busy("Starting…"), const <Widget>[]),
      OpenConnectState(:final link, :final expiresAt) => this.open(
        context,
        link,
        expiresAt,
        dismiss,
      ),
      CompletingConnectState() => (
        busy("Finishing the connection…"),
        const <Widget>[],
      ),
      RejectedConnectState(:final why) => (
        Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text("Couldn't connect the wallet."),
            if (why != null && why.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: Space.s100),
                child: Text("Reason: $why"),
              ),
          ],
        ),
        ended,
      ),
      ExpiredConnectState() => (
        const Text("The request timed out before it was approved."),
        ended,
      ),
      FailedConnectState(:final error) => (
        _Callout(message: error.message, inset: false),
        ended,
      ),
      ConnectedConnectState() => (const SizedBox.shrink(), const <Widget>[]),
    };
    return Semantics(
      liveRegion: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          said,
          if (buttons.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: Space.s300),
              child: Wrap(
                spacing: Space.s200,
                runSpacing: Space.s200,
                children: buttons,
              ),
            ),
        ],
      ),
    );
  }
}

/// A line of the history: what it was, with an adjustment's note, and when;
/// and its amount, told apart by sign and color, with what it paid and
/// where a charge came from.
class _EntryRow extends StatelessWidget {
  const _EntryRow({required this.entry});

  final CreditEntryView entry;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final entry = this.entry;
    final (:amount, :paid, :under) = entryAmount(entry);
    final small = Fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size100,
    );
    final tabular = [Fonts.featTabularNumbers];
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: Space.s400,
        vertical: Space.s200,
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(entryLabel(entry), style: Fonts.fontUI),
                if (entry.note case final note?)
                  Text(note, style: small.copyWith(fontSize: Fonts.size200)),
                Text(
                  entryWhen(entry),
                  style: small.copyWith(color: p.fgTertiary),
                ),
              ],
            ),
          ),
          const SizedBox(width: Space.s300),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                Text.rich(
                  TextSpan(
                    children: [
                      TextSpan(
                        text: amount,
                        style: TextStyle(
                          color: entry.micro > 0 ? p.success : p.foreground,
                        ),
                      ),
                      if (paid != null)
                        TextSpan(
                          text: "  $paid",
                          style: TextStyle(color: p.fgSecondary),
                        ),
                    ],
                  ),
                  textAlign: TextAlign.end,
                  style: Fonts.fontUI.copyWith(fontFeatures: tabular),
                ),
                if (under != null)
                  Text(
                    under,
                    textAlign: TextAlign.end,
                    style: small.copyWith(fontFeatures: tabular),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// Grey bars where the first page's rows will be, which hold the layout.
class _Skeleton extends StatelessWidget {
  const _Skeleton();

  @override
  Widget build(BuildContext context) {
    final color = LxPalette.of(context).sunken;
    return Semantics(
      label: "Loading the history",
      child: Column(
        children: [
          for (var i = 0; i < firstEntries; i++)
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: Space.s400,
                vertical: Space.s300,
              ),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  _Bar(width: 120, height: 14, color: color),
                  _Bar(width: 90, height: 14, color: color),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

class _Bar extends StatelessWidget {
  const _Bar({required this.width, required this.height, required this.color});

  final double width;
  final double height;
  final Color color;

  @override
  Widget build(BuildContext context) => Container(
    width: this.width,
    height: this.height,
    decoration: BoxDecoration(
      color: this.color,
      borderRadius: BorderRadius.circular(LxRadius.r200),
    ),
  );
}

/// A quiet line in a section's place.
class _Quiet extends StatelessWidget {
  const _Quiet(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(Space.s400),
    child: Text(
      this.text,
      style: Fonts.fontUI.copyWith(color: LxPalette.of(context).fgSecondary),
    ),
  );
}

/// What went wrong, in the error color, or what stands in the way, in the
/// warning color, with what to do about it.
class _Callout extends StatelessWidget {
  const _Callout({
    required this.message,
    this.action,
    this.inset = true,
    this.warn = false,
  });

  final String message;
  final Widget? action;

  /// Inset from the page's edges, as a section of its own.
  final bool inset;

  /// In the warning color: nothing failed.
  final bool warn;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final color = this.warn ? p.warning : p.error;
    return Container(
      margin: this.inset
          ? const EdgeInsets.symmetric(
              horizontal: Space.s400,
              vertical: Space.s200,
            )
          : EdgeInsets.zero,
      padding: const EdgeInsets.all(Space.s300),
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.08),
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: color.withValues(alpha: 0.4)),
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 1),
            child: Icon(LxIcons.warning, size: 18, color: color, fill: 1),
          ),
          const SizedBox(width: Space.s200),
          Expanded(
            child: Text(
              this.message,
              style: Fonts.fontUI.copyWith(
                fontSize: Fonts.size200,
                height: 1.4,
              ),
            ),
          ),
          if (this.action case final action?) ...[
            const SizedBox(width: Space.s200),
            action,
          ],
        ],
      ),
    );
  }
}

/// A small outlined button, or with no outline if `quiet`, with a spinner
/// beside its label while `busy`, when it takes no presses.
class _SmallButton extends StatelessWidget {
  const _SmallButton({
    required this.label,
    required this.onPressed,
    this.busy = false,
    this.quiet = false,
  });

  final String label;
  final VoidCallback onPressed;
  final bool busy;
  final bool quiet;

  @override
  Widget build(BuildContext context) {
    final onPressed = this.busy ? null : this.onPressed;
    final style = OutlinedButton.styleFrom(
      minimumSize: const Size(0, 32),
      padding: const EdgeInsets.symmetric(horizontal: Space.s300),
      visualDensity: VisualDensity.compact,
      textStyle: Fonts.fontButton.copyWith(fontSize: Fonts.size200),
    );
    final child = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (this.busy) ...[const Spinner(size: 12), const SizedBox(width: 6)],
        // Wraps where there is no room, as with large text on a phone.
        Flexible(child: Text(this.label)),
      ],
    );
    return this.quiet
        ? TextButton(onPressed: onPressed, style: style, child: child)
        : OutlinedButton(onPressed: onPressed, style: style, child: child);
  }
}
