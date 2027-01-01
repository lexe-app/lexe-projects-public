// Credits and refills, with disclosures for the plan, payments and activity.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CreditEntryView,
        CreditHistoryView,
        CreditsAction,
        CreditsView,
        MoreCreditsIntent,
        OpenCreditsIntent,
        RefreshCreditsIntent;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/apple.dart' show applePurchasesOf;
import 'package:lexe_bot/credits.dart'
    show
        HistoryShown,
        chooserRows,
        entryAmount,
        entryLabel,
        entryWhen,
        extraAbout,
        extraActive,
        firstEntries,
        kindsNote,
        sellsThroughApple,
        summaryPlanPrice;
import 'package:lexe_bot/credits_simple.dart'
    show
        balanceLine,
        cloudComputerNotice,
        countedCredits,
        creditNumber,
        outReason,
        planStatus,
        refillLine,
        weeklyLine;
import 'package:lexe_bot/date_format.dart' show formatDay, formatDayAndTime;
import 'package:lexe_bot/models.dart' show hasPrices;
import 'package:lexe_bot/places.dart' show Place, placesOf;
import 'package:lexe_bot/route/settings.dart' show openSettings;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        SectionLabel,
        UsageBar,
        WholeWords,
        dialogMargin,
        fitsWords,
        insetAppBar,
        openPage,
        seconds,
        takesPayment,
        wordScaler;
import 'package:lexe_bot/widget/methods.dart' show MethodsPanel;
import 'package:lexe_bot/widget/models.dart' show ModelPrices;
import 'package:lexe_bot/widget/payment.dart'
    show Callout, CreditButton, Look, ShowFocus, rowEnd;
import 'package:lexe_bot/widget/plan.dart'
    show ExtraCredits, ExtraCreditsPlacement, PlanPanel;

/// Opens the credit page: a page on a phone, a dialog on a wide screen.
/// An `action` from chat can open payment controls on arrival.
Future<void> openCredits(
  BuildContext context,
  ClientStore store, {
  CreditsAction? action,
}) => openPage(
  context,
  (inDialog) => CreditsPage(store: store, inDialog: inDialog, action: action),
);

/// Opens the account email form that unlocks free credits.
Future<void> openCreditEmail(BuildContext context, ClientStore store) =>
    openSettings(context, store, onChat: store.openChat, email: true);

/// Identifies each disclosure independently of its label.
enum _Detail { plan, methods, prices, activity }

/// The account's credit summary and details in a page or dialog.
class CreditsPage extends StatefulWidget {
  const CreditsPage({
    super.key,
    required this.store,
    this.inDialog = false,
    this.action,
  });

  final ClientStore store;

  /// Shown in a dialog, which closes, rather than a page, which goes back.
  final bool inDialog;

  /// The credit action that led here, if the user pressed one in chat.
  final CreditsAction? action;

  @override
  State<CreditsPage> createState() => _CreditsPageState();
}

/// Tracks open disclosures and reads the activity a page at a time.
class _CreditsPageState extends State<CreditsPage> {
  /// The read asked for last, which shows busy while it runs: the next
  /// page, or the first, as the page opens or on "Refresh".
  bool more = false;

  /// Whether "Load more" was pressed, so that every entry read shows.
  bool expanded = false;

  ClientStore get store => this.widget.store;

  /// The disclosures the user opened, apart from active payment flows.
  final Set<_Detail> details = {};

  /// The row to scroll to after opening the plan.
  final GlobalKey planRow = GlobalKey();

  /// The extra-credit controls, which keep their state and focus as a form
  /// opened from "Manage plan" moves to the overview.
  final GlobalKey extra = GlobalKey();

  /// Prefers live payment and balance updates to the history's snapshot.
  CreditsView? get credits =>
      this.store.credits.value ?? this.store.creditHistory.value?.credits;

  /// Reveals the plan and, if requested and available, its payment chooser.
  void openPlan(CreditsView credits, {bool choose = false}) {
    this.setState(() => this.details.add(_Detail.plan));
    if (choose && takesPayment && chooserRows(credits).isNotEmpty) {
      placesOf(this.store).openChooser(Place.plan);
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final context = this.planRow.currentContext;
      if (context == null) return;
      Scrollable.ensureVisible(context, alignment: 0.1);
    });
  }

  @override
  void initState() {
    super.initState();
    this.store.dispatch(const OpenCreditsIntent());
    if (this.widget.action == CreditsAction.reviewPayment) {
      this.details.add(_Detail.plan);
    }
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

  /// The history: its heading with "Refresh", then its first few rows, or
  /// what stands in their place, and "Load more" at their end, which shows
  /// the rest read and then reads on; each a child of the page's list. Under
  /// them all is an open row's room.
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
    final tryAgain = Align(
      alignment: Alignment.centerLeft,
      child: CreditButton(label: "Try again", onPressed: refresh, small: true),
    );
    return [
      SectionLabel(
        "ACTIVITY",
        // By the entries' amounts, as the label's end is a little further.
        trailing: shown == HistoryShown.entries
            ? Padding(
                padding: const EdgeInsets.only(right: Space.s100),
                child: CreditButton(
                  label: "Refresh",
                  busy: loading && !this.more,
                  onPressed: refresh,
                  small: true,
                ),
              )
            : null,
      ),
      const _Note("Credits update after charges post."),
      _Note(kindsNote(this.credits?.offer.searchPrice)),
      if (history == null || shown != HistoryShown.entries)
        switch (shown) {
          HistoryShown.failed => _Inset(
            Callout(lines: [error!.message], children: [tryAgain]),
            last: true,
          ),
          HistoryShown.empty => const _Quiet("No charges or payments yet"),
          _ => const _Skeleton(),
        }
      else ...[
        if (error != null && !this.more)
          _Inset(Callout(lines: [error.message], children: [tryAgain])),
        for (final entry
            in folded ? history.entries.take(firstEntries) : history.entries)
          _EntryRow(entry: entry),
        if (moreFailed) _Inset(Callout(lines: [error.message])),
        if (folded || history.more || moreFailed)
          Padding(
            padding: EdgeInsets.only(
              top: Space.s400,
              bottom: rowEnd - CreditButton.tapRoom(this.context, small: true),
            ),
            child: Center(
              child: CreditButton(
                label: moreFailed ? "Try again" : "Load more",
                busy: loading && this.more,
                onPressed: folded
                    ? () => this.setState(() => this.expanded = true)
                    : () => this.read(more: true),
                small: true,
              ),
            ),
          )
        else
          // Past the last entry's own.
          const SizedBox(height: rowEnd - Space.s200),
      ],
    ];
  }

  @override
  Widget build(BuildContext context) {
    final store = this.widget.store;
    final p = LxPalette.of(context);
    final inDialog = this.widget.inDialog;
    final background = inDialog ? p.surface : p.background;
    final margin = inDialog ? dialogMargin : EdgeInsets.zero;
    return Scaffold(
      backgroundColor: background,
      appBar: insetAppBar(
        AppBar(
          backgroundColor: background,
          title: const Text("Credits"),
          automaticallyImplyLeading: false,
          leading: IconButton(
            tooltip: "Close",
            onPressed: () => Navigator.of(context).pop(),
            icon: Icon(inDialog ? LxIcons.close : LxIcons.back),
          ),
        ),
        margin,
      ),
      body: ShowFocus(
        child: ListenableBuilder(
          listenable: Listenable.merge([
            store.credits,
            store.creditHistory,
            store.models,
            placesOf(store),
            ?applePurchasesOf(store),
            seconds,
          ]),
          builder: (context, _) {
            final history = store.creditHistory.value;
            final credits = this.credits;
            return ListView(
              padding: margin.copyWith(bottom: Space.s600),
              children: [
                Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: this.content(context, credits, history),
                ),
              ],
            );
          },
        ),
      ),
    );
  }

  /// Builds the overview and disclosures from the current credits and activity.
  List<Widget> content(
    BuildContext context,
    CreditsView? credits,
    CreditHistoryView? history,
  ) {
    final store = this.store;
    final models = store.models.value;
    final summary = credits?.summary;
    // Older snapshots can still show plan and payment details before a read.
    if (credits == null || summary == null) {
      return [
        if (credits != null) ...[
          const SectionLabel("PLAN"),
          PlanPanel(store: store, credits: credits),
          const SectionLabel("PAYMENT METHODS"),
          MethodsPanel(store: store, credits: credits),
        ],
        if (hasPrices(models)) ...[
          const SectionLabel("MODEL PRICES"),
          if (credits != null) _Note(credits.worth),
          _Inset(ModelPrices(models: models)),
        ],
        ...this.history(history),
      ];
    }

    final manage =
        summary.plan is! rs.FreeCreditsPlan &&
        summary.plan is! rs.NoPlanCreditsPlan;
    final places = placesOf(store);
    final flow = places.flowPlace(credits);
    final apple = applePurchasesOf(store);
    final weekly = credits.plan?.allowance;
    final active = extraActive(credits);
    final inGrace = active && summary.plan is rs.PaymentDueCreditsPlan;
    final canBuy =
        active &&
        summary.action == CreditsAction.buyCredits &&
        (takesPayment ||
            (apple != null &&
                sellsThroughApple(credits.offer) &&
                credits.offer.apple!.packs.isNotEmpty));
    final buying =
        active && takesPayment && places.isOpen(Place.extra, credits);
    final showExtra = summary.saved > 0 || canBuy || buying;
    return [
      _PlanTop(
        summary: summary,
        price: summaryPlanPrice(summary, apple: apple),
        action: switch (summary.action) {
          CreditsAction.seePlan => CreditButton(
            label: manage ? "Restart plan" : "Start plan",
            onPressed: () => this.openPlan(credits, choose: true),
            look: Look.primary,
            wide: true,
          ),
          CreditsAction.reviewPayment => CreditButton(
            label: "Review payment",
            onPressed: () => this.openPlan(credits),
            look: Look.primary,
            wide: true,
          ),
          CreditsAction.addEmail => CreditButton(
            label: "Add email",
            onPressed: () => openCreditEmail(context, store),
            look: Look.primary,
            wide: true,
          ),
          _ => null,
        },
      ),
      _Overview(summary: summary, hasWeekly: weekly != null),
      if (weekly != null) _WeeklyCredits(weekly, summary.refill),
      if (showExtra)
        _CreditPart(
          title: "Extra credits",
          amount: creditNumber(summary.saved),
          muted: summary.standing is rs.OutCreditsStanding && weekly == null,
          children: [
            if (extraAbout(credits) case final line?) Text(line),
            if (canBuy || buying)
              ExtraCredits(
                key: this.extra,
                store: store,
                credits: credits,
                placement: ExtraCreditsPlacement.overview,
                offered: canBuy,
                openOnMount: this.widget.action == CreditsAction.buyCredits,
              ),
          ],
        ),
      this.detail(
        _Detail.plan,
        manage ? "Manage plan" : "Plan details",
        () => [
          PlanPanel(
            store: store,
            credits: credits,
            showCreditParts: false,
            end: rowEnd,
            // New top-ups during grace start here.
            extraPurchase:
                active && !canBuy && !buying && (!takesPayment || inGrace)
                ? ExtraCredits(
                    key: this.extra,
                    store: store,
                    credits: credits,
                    placement: ExtraCreditsPlacement.management,
                  )
                : null,
          ),
        ],
        key: this.planRow,
        active:
            places.isOpen(Place.plan, credits) ||
            places.isOpen(Place.retry, credits),
      ),
      this.detail(
        _Detail.methods,
        "Payment methods",
        () => [MethodsPanel(store: store, credits: credits, end: rowEnd)],
        active:
            places.isOpen(Place.add, credits) ||
            (flow?.startsWith("wallet:") ?? false),
      ),
      if (hasPrices(models))
        this.detail(
          _Detail.prices,
          "Model prices",
          () => [
            _Note(credits.worth),
            _Inset(ModelPrices(models: models), last: true),
          ],
        ),
      this.detail(_Detail.activity, "Activity", () => this.history(history)),
    ];
  }

  /// Opens a disclosure in place and keeps it open while its flow is `active`.
  /// Its `body` ends in [rowEnd] of room over the divider.
  Widget detail(
    _Detail detail,
    String label,
    List<Widget> Function() body, {
    Key? key,
    bool active = false,
  }) {
    final open = active || this.details.contains(detail);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Semantics(
          expanded: open,
          child: ListTile(
            key: key,
            minTileHeight: 48,
            title: Text(label),
            // [Icons] has no weights, so a Mac thickens its chevrons.
            trailing: Fonts.thickened
                ? Icon(open ? LxIcons.chevronUp : LxIcons.chevronDown)
                : Icon(open ? Icons.expand_less : Icons.expand_more),
            onTap: active
                ? null
                : () => this.setState(() {
                    if (open) {
                      this.details.remove(detail);
                    } else {
                      this.details.add(detail);
                    }
                  }),
          ),
        ),
        if (open) ...body(),
        const Divider(height: 1),
      ],
    );
  }
}

/// The usable balance, next refill and any account-wide spending notice.
class _Overview extends StatelessWidget {
  const _Overview({required this.summary, required this.hasWeekly});

  final rs.CreditsSummary summary;
  final bool hasWeekly;

  @override
  Widget build(BuildContext context) {
    final summary = this.summary;
    final p = LxPalette.of(context);
    final refill = summary.refill is rs.DailyCreditsRefill
        ? refillLine(summary)
        : null;
    final reason = switch (summary.standing) {
      rs.OutCreditsStanding(why: rs.WhyOut.daySpent) when refill != null =>
        null,
      rs.OutCreditsStanding(why: rs.WhyOut.usedUp) when this.hasWeekly => null,
      rs.OutCreditsStanding(why: rs.WhyOut.belowZero) when summary.owed > 0 =>
        null,
      rs.OutCreditsStanding() => outReason(summary),
      _ => null,
    };
    final soft = context.fonts.fontUI.copyWith(color: p.fgSecondary);
    return Padding(
      padding: const EdgeInsets.all(Space.s400),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Space.s200,
        children: [
          Semantics(
            header: true,
            child: WholeWords(
              balanceLine(summary),
              style: context.fonts.fontUI.copyWith(
                color: summary.standing is rs.LowCreditsStanding
                    ? p.fgWarning
                    : p.foreground,
                fontSize: Fonts.size700,
                fontVariations: [context.fonts.weightSemiBold],
                fontFeatures: [Fonts.featTabularNumbers],
              ),
            ),
          ),
          if (summary.owed > 0)
            Text(
              "You owe ${countedCredits(summary.owed)}.",
              style: soft.copyWith(color: p.fgWarning),
            ),
          if (reason != null) Text(reason, style: soft),
          if (refill != null) Text(refill, style: soft),
          if (summary.trialWaiting case final waiting?)
            Text(
              "Your trial's ${countedCredits(waiting)} will arrive on a later day.",
              style: soft,
            ),
          if (summary.plan is rs.FreeCreditsPlan &&
              summary.computerSpent &&
              summary.standing is! rs.OutCreditsStanding)
            Text(cloudComputerNotice, style: soft),
        ],
      ),
    );
  }
}

/// Shows the plan's cost, dates and the one action available from the overview.
class _PlanTop extends StatelessWidget {
  const _PlanTop({
    required this.summary,
    required this.price,
    required this.action,
  });

  final rs.CreditsSummary summary;
  final String? price;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final rs.CreditsSummary(:plan, action: next, :planWeeklyCredits) =
        this.summary;
    final free = plan is rs.FreeCreditsPlan;
    final offers = free && next == CreditsAction.seePlan;
    final soft = context.fonts.fontUI.copyWith(color: p.fgSecondary);
    final warning = soft.copyWith(color: p.fgWarning);
    String date(int at) => formatDay(at * 1000);
    final files = switch (plan) {
      rs.EndsCreditsPlan(:final filesAt) ||
      rs.ComplimentaryCreditsPlan(:final filesAt) ||
      rs.PaymentDueCreditsPlan(paused: true, :final filesAt) ||
      rs.AppleRetryingCreditsPlan(:final filesAt) ||
      rs.EndedCreditsPlan(:final filesAt) => filesAt,
      _ => null,
    };
    return Container(
      padding: const EdgeInsets.all(Space.s400),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: p.border)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Space.s200,
        children: [
          _PlanPrice(plan: plan, price: free ? r"$0" : this.monthlyPrice),
          if (offers) ...[
            const Divider(height: Space.s300),
            if (this.monthlyPrice case final price?)
              Text(
                price,
                style: context.fonts.fontUI.copyWith(
                  fontVariations: [context.fonts.weightSemiBold],
                  fontFeatures: [Fonts.featTabularNumbers],
                ),
              ),
          ],
          if (!free || offers) ...[
            ...switch (plan) {
              rs.FreeCreditsPlan() || rs.NoPlanCreditsPlan() => [
                Text(
                  "${countedCredits(planWeeklyCredits)} a week and your own cloud computer.",
                  style: soft,
                ),
              ],
              rs.RenewsCreditsPlan(:final at) => [
                Text("Renews on ${date(at)}.", style: soft),
              ],
              rs.EndsCreditsPlan(:final at) => [
                Text("Ends on ${date(at)}.", style: soft),
              ],
              rs.ComplimentaryCreditsPlan(:final until) => [
                Text("Free until ${date(until)}.", style: soft),
              ],
              rs.PaymentDueCreditsPlan(
                :final failedPrice,
                :final paused,
                :final since,
                :final graceUntil,
              ) =>
                [
                  Text(
                    failedPrice == null
                        ? "Your plan payment is due."
                        : "Your $failedPrice payment failed.",
                    style: warning,
                  ),
                  Text(
                    paused
                        ? "Paused since ${date(since)}."
                        : "Chat works until ${formatDayAndTime(graceUntil * 1000)}.",
                    style: warning,
                  ),
                ],
              rs.AppleRetryingCreditsPlan(:final since) => [
                Text(
                  "Apple has been retrying your payment since ${date(since)}.",
                  style: warning,
                ),
              ],
              rs.EndedCreditsPlan(:final at) ||
              rs.BrokenCreditsPlan(
                :final at,
              ) => [Text("Ended on ${date(at)}.", style: soft)],
              rs.UnknownCreditsPlan() => [
                Text("The plan status is unavailable.", style: soft),
              ],
            },
            if (files != null)
              Text(
                "Cloud files may be deleted from ${date(files)}. Your chats stay.",
                style: warning,
              ),
          ],
          ?this.action,
        ],
      ),
    );
  }

  String? get monthlyPrice =>
      this.price == null ? null : "${this.price} a month";
}

/// Pairs a plan name with its price when the storefront provides one.
class _PlanPrice extends StatelessWidget {
  const _PlanPrice({required this.plan, required this.price});

  final rs.CreditsPlan plan;
  final String? price;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final style = context.fonts.fontUI.copyWith(
      fontVariations: [context.fonts.weightSemiBold],
    );
    final warn =
        this.plan is rs.PaymentDueCreditsPlan ||
        this.plan is rs.AppleRetryingCreditsPlan;
    return OverflowBar(
      alignment: MainAxisAlignment.spaceBetween,
      spacing: Space.s200,
      overflowSpacing: Space.s100,
      children: [
        Semantics(
          header: true,
          child: Wrap(
            spacing: Space.s200,
            runSpacing: Space.s100,
            children: [
              Text("Plan", style: style),
              Text(
                planStatus(this.plan),
                style: style.copyWith(
                  color: warn ? p.fgWarning : p.fgSecondary,
                ),
              ),
            ],
          ),
        ),
        if (this.price case final price?)
          Text(
            price,
            style: style.copyWith(fontFeatures: [Fonts.featTabularNumbers]),
          ),
      ],
    );
  }
}

class _WeeklyCredits extends StatelessWidget {
  const _WeeklyCredits(this.allowance, this.refill);

  final rs.AllowanceView allowance;
  final rs.CreditsRefill? refill;

  @override
  Widget build(BuildContext context) {
    final allowance = this.allowance;
    final left = "${allowance.left} of ${allowance.size} left";
    return _CreditPart(
      title: "Weekly credits",
      amount: left,
      warn: allowance.usedUp,
      children: [
        UsageBar(
          value: (100 - allowance.percentUsed) / 100,
          label: left,
          warn: allowance.usedUp,
        ),
        if (weeklyLine(allowance, this.refill) case final line?) Text(line),
      ],
    );
  }
}

class _CreditPart extends StatelessWidget {
  const _CreditPart({
    required this.title,
    required this.amount,
    required this.children,
    this.warn = false,
    this.muted = false,
  });

  final String title;
  final String amount;
  final List<Widget> children;
  final bool warn;
  final bool muted;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final radius = BorderRadius.circular(LxRadius.r300);
    final style = context.fonts.fontUI.copyWith(
      fontVariations: [context.fonts.weightSemiBold],
      fontSize: Fonts.size300,
    );
    return Container(
      margin: const EdgeInsets.fromLTRB(Space.s400, 0, Space.s400, Space.s300),
      decoration: BoxDecoration(
        color: p.surface,
        border: Border.all(color: p.border),
        borderRadius: radius,
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ColoredBox(
            color: p.sunken,
            child: Padding(
              padding: const EdgeInsets.all(Space.s300),
              child: OverflowBar(
                alignment: MainAxisAlignment.spaceBetween,
                spacing: Space.s200,
                overflowSpacing: Space.s100,
                children: [
                  Semantics(
                    header: true,
                    child: Text(this.title, style: style),
                  ),
                  Text(
                    this.amount,
                    style: style.copyWith(
                      color: this.warn
                          ? p.fgWarning
                          : this.muted
                          ? p.fgSecondary
                          : p.foreground,
                      fontFeatures: [Fonts.featTabularNumbers],
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (this.children.isNotEmpty)
            Padding(
              padding: const EdgeInsets.all(Space.s300),
              child: DefaultTextStyle.merge(
                style: context.fonts.fontUI.copyWith(color: p.fgSecondary),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: Space.s200,
                  children: this.children,
                ),
              ),
            ),
        ],
      ),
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
      style: context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).fgSecondary,
        fontSize: Fonts.size200,
        height: 1.4,
      ),
    ),
  );
}

/// A line of the history: what it was, with an adjustment's note, and when;
/// and its amount, told apart by sign and color, with what it paid and
/// where a charge came from. The amount goes under the rest where a column
/// beside it would split a word.
class _EntryRow extends StatelessWidget {
  const _EntryRow({required this.entry});

  final CreditEntryView entry;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final entry = this.entry;
    final (:amount, :paid, :under) = entryAmount(entry);
    final label = entryLabel(entry);
    final when = entryWhen(entry);
    final tabular = [Fonts.featTabularNumbers];
    final small = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size100,
    );
    final noteStyle = small.copyWith(fontSize: Fonts.size200);
    final amountStyle = context.fonts.fontUI.copyWith(fontFeatures: tabular);
    final underStyle = small.copyWith(fontFeatures: tabular);

    final what = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        WholeWords(label, style: context.fonts.fontUI),
        if (entry.note case final note?) WholeWords(note, style: noteStyle),
        Text(when, style: small),
      ],
    );
    Widget amounts({required bool beside, TextScaler? scaler}) {
      final align = beside ? TextAlign.end : TextAlign.start;
      return Column(
        crossAxisAlignment: beside
            ? CrossAxisAlignment.end
            : CrossAxisAlignment.start,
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
            textAlign: align,
            textScaler: scaler,
            style: amountStyle,
          ),
          if (under != null) Text(under, textAlign: align, style: underStyle),
        ],
      );
    }

    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: Space.s400,
        vertical: Space.s200,
      ),
      child: LayoutBuilder(
        builder: (context, room) {
          final beside = fitsWords(context, (room.maxWidth - Space.s300) / 2, [
            (label, context.fonts.fontUI),
            if (entry.note case final note?) (note, noteStyle),
            (when, small),
            (amount, amountStyle),
            if (paid != null) (paid, amountStyle),
            if (under != null) (under, underStyle),
          ]);
          if (!beside) {
            final scaler = wordScaler(
              context,
              room.maxWidth,
              amount,
              style: amountStyle,
            );
            return Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                what,
                amounts(beside: false, scaler: scaler),
              ],
            );
          }
          return Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: Space.s300,
            children: [
              Expanded(child: what),
              Expanded(child: amounts(beside: true)),
            ],
          );
        },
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
              padding: EdgeInsets.fromLTRB(
                Space.s400,
                Space.s300,
                Space.s400,
                i < firstEntries - 1 ? Space.s300 : rowEnd,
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

/// A placeholder for one value while activity loads.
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
      style: context.fonts.fontUI.copyWith(
        color: LxPalette.of(context).fgSecondary,
      ),
    ),
  );
}

/// A callout inset from the page's edges, as a section of its own, which may
/// be the `last` in an open row.
class _Inset extends StatelessWidget {
  const _Inset(this.child, {this.last = false});

  final Widget child;
  final bool last;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.fromLTRB(
      Space.s400,
      Space.s200,
      Space.s400,
      this.last ? rowEnd : Space.s200,
    ),
    child: this.child,
  );
}
