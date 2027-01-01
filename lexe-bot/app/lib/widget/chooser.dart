// Picking how to pay, in place, as the web's `credits/Chooser.svelte` does.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CheckPaymentIntent,
        CreditsView,
        FailedPaymentState,
        PastedConnectHow,
        PayWith;
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart' show SchedulerBinding;
import 'package:lexe_bot/credits.dart'
    show
        Choice,
        ChooserRow,
        RowIcon,
        choiceOf,
        chooserRows,
        connectHint,
        failureWords,
        firstRow,
        paymentKey;
import 'package:lexe_bot/places.dart' show Places;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show Balanced, Marked, WholeWords, fitsWords;
import 'package:lexe_bot/widget/payment.dart'
    show
        BusyLine,
        Buttons,
        Callout,
        CreditButton,
        KeepFocus,
        Look,
        PaymentPanel,
        bringIntoView;
import 'package:lexe_bot/widget/wallet_connect.dart' show WalletConnect;

/// How a chooser's legend shows: as a question over it, as a form field's
/// label, or to a screen reader alone.
enum LegendAs { heading, label, hidden }

/// Picks how to pay, as a list of radio rows: the methods added, then what
/// isn't added yet, a card or a wallet, and with `invoice` a one-off
/// invoice. The main button acts on the pick, and a payment it starts shows
/// in the buttons' place, or, once failed, says why over them; "Cancel"
/// closes it. A wallet connects across the list, under its row, and is
/// then picked. What it starts shows in `place`.
class Chooser extends StatefulWidget {
  const Chooser({
    super.key,
    required this.places,
    required this.credits,
    required this.place,
    required this.legend,
    this.legendAs = LegendAs.heading,
    this.onlyNew = false,
    this.invoice = false,
    required this.picked,
    this.hint,
    required this.label,
    this.busy,
    this.disabled = false,
    this.focus = false,
    required this.act,
    required this.onCancel,
  });

  final Places places;
  final CreditsView credits;
  final String place;
  final String legend;
  final LegendAs legendAs;

  /// Only what may be added, not the methods added.
  final bool onlyNew;

  /// Offers to pay one invoice, last.
  final bool invoice;

  /// The method picked for this purpose before, which starts picked.
  final PayWith? picked;

  /// A line above the buttons.
  final String? hint;

  /// The main button's words for a choice.
  final String Function(Choice choice) label;

  /// What shows in the buttons' place while the core changes what they
  /// asked.
  final String? busy;

  /// Whether the main button is off, as for an amount not allowed.
  final bool disabled;

  /// Whether the list takes focus as it opens.
  final bool focus;

  /// Acts on a choice.
  final ValueChanged<Choice> act;
  final VoidCallback onCancel;

  @override
  State<Chooser> createState() => ChooserState();
}

class ChooserState extends State<Chooser> {
  /// Each row's radio, by its key.
  final Map<String, FocusNode> radios = {};

  /// What shows in the buttons' place, whose first control takes focus as
  /// what held it goes.
  final FocusNode shown = FocusNode(skipTraversal: true);

  /// The flow under the wallet's row, whose first control takes focus as
  /// what held it goes.
  final FocusNode flowNode = FocusNode(skipTraversal: true);

  final GlobalKey mainButton = GlobalKey();

  /// The main button with "Cancel", beside it or wrapped under it.
  final GlobalKey buttons = GlobalKey();

  @override
  void initState() {
    super.initState();
    if (this.widget.focus) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (this.mounted) this.radios[this.selected]?.requestFocus();
      });
    }
  }

  @override
  void dispose() {
    for (final node in this.radios.values) {
      node.dispose();
    }
    this.shown.dispose();
    this.flowNode.dispose();
    super.dispose();
  }

  Places get places => this.widget.places;
  CreditsView get credits => this.widget.credits;

  List<ChooserRow> get rows => chooserRows(
    this.credits,
    onlyNew: this.widget.onlyNew,
    invoice: this.widget.invoice,
  );

  /// The row picked: the flow's, the user's, the payment's, or the first.
  String? get selected {
    final place = this.widget.place;
    if (this.places.flowIn(place, this.credits) != null) return "connect";
    final rows = this.rows;
    bool open(String? key) => rows.any((row) => row.key == key && !row.off);
    final pick = this.places.picks[place];
    if (open(pick)) return pick;
    final payment = this.places.paymentIn(place, this.credits);
    final paying = payment == null ? null : paymentKey(this.credits, payment);
    if (open(paying)) return paying;
    return firstRow(rows, this.widget.picked);
  }

  /// Acts on the pick, unless anything runs or the button is off; as the
  /// main button does, and Enter in a form around it.
  void go() {
    final selected = this.selected;
    final choice = selected == null ? null : choiceOf(this.credits, selected);
    if (choice == null || selected == null) return;
    if (this.locked || this.widget.disabled) return;
    this.places.pick(this.widget.place, selected);
    this.widget.act(choice);
  }

  /// Scrolls to the main button and "Cancel", or without a main button, as
  /// for a wallet yet to connect, to the row picked.
  void showButtons() {
    final context = this.mainButton.currentContext == null
        ? this.radios[this.selected]?.context
        : this.buttons.currentContext;
    if (context != null) bringIntoView(context);
  }

  /// The pick holds while anything runs.
  bool get locked {
    final place = this.widget.place;
    final payment = this.places.paymentIn(place, this.credits);
    return this.widget.busy != null ||
        this.places.flowIn(place, this.credits) != null ||
        (payment != null && payment.state is! FailedPaymentState);
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final place = this.widget.place;
    final places = this.places;
    final credits = this.credits;
    final rows = this.rows;
    final payment = places.paymentIn(place, credits);
    final failed = payment?.state is FailedPaymentState ? payment : null;
    final flow = places.flowIn(place, credits);
    final selected = this.selected;
    final choice = selected == null ? null : choiceOf(credits, selected);
    final locked = this.locked;
    final busy = this.widget.busy;
    final hint = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );

    Widget row(ChooserRow row) {
      final enabled = !row.off && !(locked && selected != row.key);
      final picked = selected == row.key;
      final radio = this.radios.putIfAbsent(row.key, FocusNode.new);
      final name = context.fonts.fontUI.copyWith(
        color: row.off ? p.fgSecondary : p.foreground,
        fontVariations: [context.fonts.weightMedium],
      );
      final line = hint.copyWith(
        color: row.off ? p.warning : p.fgSecondary,
        height: 1.3,
      );
      return MergeSemantics(
        child: InkWell(
          onTap: enabled ? () => places.pick(place, row.key) : null,
          canRequestFocus: false,
          mouseCursor: enabled
              ? SystemMouseCursors.click
              : SystemMouseCursors.forbidden,
          child: Container(
            color: picked ? p.foreground.withValues(alpha: 0.05) : null,
            constraints: const BoxConstraints(minHeight: 52),
            padding: const EdgeInsets.fromLTRB(
              Space.s200,
              Space.s200,
              Space.s400,
              Space.s200,
            ),
            child: Marked(
              align: CrossAxisAlignment.center,
              mark: Row(
                mainAxisSize: MainAxisSize.min,
                spacing: Space.s100,
                children: [
                  Radio<String>(
                    value: row.key,
                    enabled: enabled,
                    focusNode: radio,
                  ),
                  Icon(
                    switch (row.icon) {
                      RowIcon.card => LxIcons.card,
                      RowIcon.wallet => LxIcons.wallet,
                      RowIcon.zap => LxIcons.effect,
                    },
                    size: 20,
                    color: picked ? p.foreground : p.fgSecondary,
                  ),
                ],
              ),
              width: kMinInteractiveDimension + Space.s100 + 20,
              gap: Space.s300,
              fits: (width) => fitsWords(context, width, [
                (row.name, name),
                (row.line, line),
              ]),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  WholeWords(row.name, style: name),
                  Balanced(child: Text(row.line, style: line)),
                ],
              ),
            ),
          ),
        ),
      );
    }

    final List<Widget> list = [
      for (final r in rows) ...[
        row(r),
        if (r.key == "connect" && selected == "connect")
          Container(
            color: p.foreground.withValues(alpha: 0.05),
            padding: const EdgeInsets.fromLTRB(
              Space.s400,
              Space.s200,
              Space.s400,
              Space.s450,
            ),
            child: Focus(
              focusNode: this.flowNode,
              child: WalletConnect(
                panel: flow,
                lead:
                    "Connect a Lightning wallet to let lexe.bot charge the "
                    "wallet.",
                hint: connectHint(credits),
                onConnect: (how) => places.connectWallet(place, how),
                onPaste: (uri, wallet) => places.connectWallet(
                  place,
                  PastedConnectHow(uri: uri, wallet: wallet),
                ),
                onDismiss: places.dismissFlow,
              ),
            ),
          ),
      ],
    ];

    final legend = Text(
      this.widget.legend,
      style: switch (this.widget.legendAs) {
        LegendAs.label => context.fonts.fontUI.copyWith(
          color: p.foreground,
          fontSize: Fonts.size200,
          fontVariations: [context.fonts.weightMedium],
        ),
        _ => context.fonts.fontUI.copyWith(
          color: p.foreground,
          fontVariations: [context.fonts.weightSemiBold],
        ),
      },
    );

    // Focus that goes with what changed goes to what takes its place: a
    // payment's or a flow's first control, or the line that waits, else
    // the row picked.
    return KeepFocus(
      watch: (payment?.state.runtimeType, flow?.runtimeType, busy, selected),
      target: () => payment != null || busy != null
          ? this.shown
          : flow != null
          ? this.flowNode
          : this.radios[this.selected],
      child: Semantics(
        container: true,
        label: this.widget.legendAs == LegendAs.hidden
            ? this.widget.legend
            : null,
        explicitChildNodes: true,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Space.s300,
          children: [
            if (this.widget.legendAs != LegendAs.hidden)
              Padding(
                padding: EdgeInsets.only(
                  bottom: this.widget.legendAs == LegendAs.label
                      ? 0
                      : Space.s100,
                ),
                child: Semantics(header: true, child: legend),
              ),
            RadioGroup<String>(
              groupValue: selected,
              onChanged: (key) {
                if (key != null) places.pick(place, key);
              },
              child: Container(
                clipBehavior: Clip.antiAlias,
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(LxRadius.r300),
                  border: Border.all(color: p.border),
                ),
                child: Material(
                  type: MaterialType.transparency,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (final (i, child) in list.indexed) ...[
                        // A rule between rows, none over a flow.
                        if (i > 0 && child is! Container)
                          Divider(height: 1, color: p.border),
                        child,
                      ],
                    ],
                  ),
                ),
              ),
            ),
            if (this.widget.hint case final text?)
              Balanced(child: Text(text, style: hint)),
            if (failed != null)
              Callout(
                title: failureWords(failed).heading,
                lines: failureWords(failed).lines,
              ),
            Focus(
              focusNode: this.shown,
              child: switch ((payment, busy, flow)) {
                (final payment?, _, _) when failed == null => PaymentPanel(
                  payment: payment,
                  onCheck: () =>
                      places.store.dispatch(const CheckPaymentIntent()),
                  onDismiss: places.dismissPayment,
                  onAgain: places.payment?.place == place
                      ? () => places.payAgain(place)
                      : null,
                ),
                (_, final busy?, _) => Align(
                  alignment: Alignment.centerLeft,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(minHeight: 44),
                    child: Semantics(
                      liveRegion: true,
                      child: BusyLine(busy, small: true),
                    ),
                  ),
                ),
                (_, _, null) => Padding(
                  padding: const EdgeInsets.only(top: Space.s100),
                  child: Buttons(
                    key: this.buttons,
                    children: [
                      if (choice != null)
                        CreditButton(
                          key: this.mainButton,
                          label: this.widget.label(choice),
                          onPressed: this.widget.disabled ? null : this.go,
                          look: Look.primary,
                        ),
                      CreditButton(
                        label: "Cancel",
                        onPressed: this.widget.onCancel,
                        look: Look.ghost,
                      ),
                    ],
                  ),
                ),
                _ => const SizedBox.shrink(),
              },
            ),
          ],
        ),
      ),
    );
  }
}
