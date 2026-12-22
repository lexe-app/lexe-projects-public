// The credit page: what the account may spend, the plan with its extra
// credits, its payment methods, the models' prices, and its history, newest
// first, read a page at a time. Payments by card go through Stripe's page,
// in the system browser. Where the app takes no payment, as on iOS, it says
// where to pay instead.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CreditEntryView,
        CreditHistoryView,
        CreditsView,
        MoreCreditsIntent,
        OpenCreditsIntent,
        RefreshCreditsIntent;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/credits.dart'
    show
        HistoryShown,
        Summary,
        SummaryFree,
        SummaryLeft,
        SummaryOut,
        entryAmount,
        entryLabel,
        entryWhen,
        firstEntries,
        kindsNote;
import 'package:lexe_bot/models.dart' show hasPrices;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show SectionLabel, dialogMargin, insetAppBar, openPage;
import 'package:lexe_bot/widget/methods.dart' show MethodsPanel;
import 'package:lexe_bot/widget/models.dart' show ModelPrices;
import 'package:lexe_bot/widget/payment.dart'
    show Callout, CreditButton, ShowFocus;
import 'package:lexe_bot/widget/plan.dart' show PlanPanel;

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

class _CreditsPageState extends State<CreditsPage> {
  /// The read asked for last, which shows busy while it runs: the next
  /// page, or the first, as the page opens or on "Refresh".
  bool more = false;

  /// Whether "Load more" was pressed, so that every entry read shows.
  bool expanded = false;

  ClientStore get store => this.widget.store;

  /// As the history's first page said it, or the account since.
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
    final tryAgain = Align(
      alignment: Alignment.centerLeft,
      child: CreditButton(label: "Try again", onPressed: refresh, small: true),
    );
    return [
      SectionLabel(
        "HISTORY",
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
      _Note(kindsNote(this.credits?.offer.searchPrice)),
      if (history == null || shown != HistoryShown.entries)
        switch (shown) {
          HistoryShown.failed => _Inset(
            Callout(lines: [error!.message], children: [tryAgain]),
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
            padding: const EdgeInsets.all(Space.s400),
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
          ),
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
          ]),
          builder: (context, _) {
            final history = store.creditHistory.value;
            final credits = this.credits;
            return ListView(
              padding: margin.copyWith(bottom: Space.s600),
              children: [
                if (credits != null) ...[
                  _Summary(credits: credits),
                  const SectionLabel("PLAN"),
                  // Apart from its label, as each child of the list is, and
                  // from the next section.
                  Semantics(
                    container: true,
                    child: Padding(
                      padding: const EdgeInsets.only(bottom: Space.s300),
                      child: PlanPanel(store: store, credits: credits),
                    ),
                  ),
                  const SectionLabel("PAYMENT METHODS"),
                  Semantics(
                    container: true,
                    child: Padding(
                      padding: const EdgeInsets.only(bottom: Space.s300),
                      child: MethodsPanel(store: store, credits: credits),
                    ),
                  ),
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
      ),
    );
  }
}

/// What the page says first: on the free tier, the day's credits; why the
/// account can spend nothing, or what it may spend and where that comes
/// from; then what a credit is worth.
class _Summary extends StatelessWidget {
  const _Summary({required this.credits});

  final CreditsView credits;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      switch (Summary.of(this.credits)) {
        SummaryFree(:final lead, :final trial) => _Lines(
          first: lead,
          style: Fonts.fontUI.copyWith(
            fontSize: Fonts.size400,
            fontVariations: [Fonts.weightSemiBold],
          ),
          second: trial,
        ),
        SummaryOut(:final why) => _Inset(Callout(lines: [why], alert: false)),
        SummaryLeft(:final left, :final from) => _Lines(
          first: left,
          style: Fonts.fontUI.copyWith(
            fontSize: Fonts.size700,
            fontVariations: [Fonts.weightSemiBold],
            fontFeatures: [Fonts.featTabularNumbers],
          ),
          second: from,
        ),
      },
      _Note(this.credits.worth),
    ],
  );
}

/// The summary's lines: `first` in `style`, then `second`, quieter.
class _Lines extends StatelessWidget {
  const _Lines({
    required this.first,
    required this.style,
    required this.second,
  });

  final String? first;
  final TextStyle style;
  final String? second;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Space.s400, Space.s400, Space.s400, 0),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (this.first case final first?) Text(first, style: this.style),
        if (this.second case final second?)
          Text(
            second,
            style: Fonts.fontUI.copyWith(
              color: LxPalette.of(context).fgSecondary,
            ),
          ),
      ],
    ),
  );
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

/// A callout inset from the page's edges, as a section of its own.
class _Inset extends StatelessWidget {
  const _Inset(this.child);

  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: Space.s400,
      vertical: Space.s200,
    ),
    child: this.child,
  );
}
