// A payment in its button's place, as it goes, and the small parts the
// Plan and Payment methods panels share: their buttons, callouts, lines
// that wait, and lists of checks. The web's `credits/PaymentPanel.svelte`.

import 'dart:async' show Timer, unawaited;
import 'dart:math' as math;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChargingPaymentState,
        ExpiredPaymentState,
        FailedPaymentState,
        FailedPortalView,
        InvoicePaymentState,
        PaidPaymentState,
        PayMethod,
        PaymentView,
        PortalView,
        PreviewNote,
        ReadyPaymentState,
        ReadyPortalView,
        StartingPaymentState,
        StartingPortalView,
        UnconfirmedPaymentState;
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;
import 'package:lexe_bot/credits.dart'
    show
        chargingLines,
        expiredLine,
        invoiceAmount,
        paidWords,
        startingLine,
        stripeLink,
        timeLeft,
        unconfirmedLines;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        Balanced,
        Marked,
        Spinner,
        WholeWords,
        busyButton,
        copyText,
        fitsWords,
        textHeight,
        wordScaler;
import 'package:lexe_bot/widget/markdown.dart' show openLink;
import 'package:lexe_bot/widget/qr.dart' show QrCode;

/// How a [CreditButton] looks: filled, outlined, or its words alone.
enum Look { primary, secondary, ghost }

/// The room under the last line of an open row on the Credits page.
const double rowEnd = Space.s400;

/// A button of the credit panels: `small` beside a line, or else as tall as
/// a tap wants; `wide` across its column; with a spinner beside its label
/// while `busy`, when it takes no presses.
class CreditButton extends StatelessWidget {
  const CreditButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.look = Look.secondary,
    this.small = false,
    this.wide = false,
    this.busy = false,
    this.icon,
    this.focusNode,
  });

  final String label;
  final VoidCallback? onPressed;
  final Look look;
  final bool small;
  final bool wide;
  final bool busy;

  /// An icon before the label.
  final IconData? icon;
  final FocusNode? focusNode;

  static double _height({required bool small}) => small ? 32 : 44;

  /// The room over and under the label, which shows once large text outgrows
  /// the height.
  static double _room({required bool small}) => small ? Space.s200 : Space.s300;

  static TextStyle _text(BuildContext context, {required bool small}) => context
      .fonts
      .fontButton
      .copyWith(fontSize: small ? Fonts.size200 : Fonts.size250);

  double get _sides => this.small ? Space.s300 : Space.s400;

  /// Whether a button `width` points wide holds each word of its label whole.
  bool fits(BuildContext context, double width) => fitsWords(
    context,
    width - this._sides * 2,
    [(this.label, CreditButton._text(context, small: this.small))],
  );

  /// The height of a button with no icon in a column `width` points wide, with
  /// its tap target.
  double heightIn(BuildContext context, double width) => math.max(
    kMinInteractiveDimension,
    textHeight(
          context,
          this.label,
          style: CreditButton._text(context, small: this.small),
          maxWidth: math.max(0, width - this._sides * 2),
        ) +
        CreditButton._room(small: this.small) * 2,
  );

  /// The part of a button's tap target under what it draws, on one line, which
  /// looks like room under it.
  static double tapRoom(BuildContext context, {bool small = false}) {
    final theme = Theme.of(context);
    if (theme.materialTapTargetSize == MaterialTapTargetSize.shrinkWrap) {
      return 0;
    }
    final text = CreditButton._text(context, small: small);
    final drawn = math.max(
      CreditButton._height(small: small),
      MediaQuery.textScalerOf(context).scale(text.fontSize!) * text.height! +
          CreditButton._room(small: small) * 2,
    );
    return math.max(0, kMinInteractiveDimension - drawn) / 2;
  }

  @override
  Widget build(BuildContext context) {
    final onPressed = this.busy ? null : this.onPressed;
    final size = Size(
      this.wide ? double.infinity : 0,
      CreditButton._height(small: this.small),
    );
    final padding = EdgeInsets.symmetric(
      horizontal: this._sides,
      vertical: CreditButton._room(small: this.small),
    );
    final text = CreditButton._text(context, small: this.small);
    final child = Row(
      mainAxisSize: this.wide ? MainAxisSize.max : MainAxisSize.min,
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        if (this.busy) ...[
          Spinner(size: this.small ? 12 : 14),
          const SizedBox(width: 6),
        ] else if (this.icon case final icon?) ...[
          Icon(icon, size: 18),
          const SizedBox(width: 6),
        ],
        // Wraps where there is no room, as with large text on a phone.
        Flexible(child: WholeWords(this.label, textAlign: TextAlign.center)),
      ],
    );
    final shape = ButtonStyle(
      minimumSize: WidgetStatePropertyAll(size),
      padding: WidgetStatePropertyAll(padding),
      textStyle: WidgetStatePropertyAll(text),
    );
    final style = this.busy ? busyButton(context, shape) : shape;
    return switch (this.look) {
      Look.primary => FilledButton(
        onPressed: onPressed,
        focusNode: this.focusNode,
        style: style,
        child: child,
      ),
      Look.secondary => OutlinedButton(
        onPressed: onPressed,
        focusNode: this.focusNode,
        style: style,
        child: child,
      ),
      Look.ghost => TextButton(
        onPressed: onPressed,
        focusNode: this.focusNode,
        style: style,
        child: child,
      ),
    };
  }
}

/// Buttons in a row, wrapping onto more where there is no room.
class Buttons extends StatelessWidget {
  const Buttons({
    super.key,
    required this.children,
    this.alignment = WrapAlignment.start,
  });

  final List<Widget> children;
  final WrapAlignment alignment;

  @override
  Widget build(BuildContext context) {
    final buttons = Wrap(
      alignment: this.alignment,
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: Space.s200,
      runSpacing: Space.s200,
      children: this.children,
    );
    // A borderless button by the edge has its words there, as a bordered
    // button's border is.
    final edge = switch (this.alignment) {
      WrapAlignment.start => this.children.firstOrNull,
      WrapAlignment.end => this.children.lastOrNull,
      _ => null,
    };
    return switch (edge) {
      CreditButton(look: Look.ghost, :final small) => Transform.translate(
        offset: Offset(
          (small ? Space.s300 : Space.s400) *
              (this.alignment == WrapAlignment.end ? 1 : -1),
          0,
        ),
        child: buttons,
      ),
      _ => buttons,
    };
  }
}

/// `words`, and at their right what may be done about them, if anything,
/// which wraps its own words, as with large text on a phone, past three
/// fifths of the width. It goes under the words where a column beside it might
/// split a word of `texts`, which are those the words show.
class Beside extends StatelessWidget {
  const Beside({
    super.key,
    required this.words,
    required this.texts,
    required this.action,
  });

  final Widget words;
  final List<(String, TextStyle)> texts;
  final Widget? action;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final action = this.action;
      if (action == null) return this.words;
      const gap = Space.s400;
      final most = constraints.maxWidth * 0.6;
      final room = constraints.maxWidth - most - gap;
      if (!fitsWords(context, room, this.texts)) {
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s200,
          children: [this.words, action],
        );
      }
      return Row(
        spacing: gap,
        children: [
          Expanded(child: this.words),
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: most),
            child: action,
          ),
        ],
      );
    },
  );
}

/// A call's `note`: whole, if it fits on one line or lists nothing, else what
/// leads its list, then each entry on a line of its own, indented.
class _Note extends StatelessWidget {
  const _Note({required this.note, required this.style});

  final PreviewNote note;
  final TextStyle style;

  /// Whether the note, as a [Text] lays it out in `context`, takes one line
  /// `width` wide.
  bool _fits(BuildContext context, double width) {
    final painter = TextPainter(
      text: TextSpan(
        text: this.note.text,
        style: DefaultTextStyle.of(context).style
            .merge(this.style)
            .merge(
              MediaQuery.boldTextOf(context)
                  ? const TextStyle(fontWeight: FontWeight.bold)
                  : null,
            ),
      ),
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
    )..layout(maxWidth: width);
    try {
      return painter.computeLineMetrics().length == 1;
    } finally {
      painter.dispose();
    }
  }

  @override
  Widget build(BuildContext context) {
    final whole = Balanced(child: Text(this.note.text, style: this.style));
    final list = this.note.list;
    if (list == null) return whole;
    return LayoutBuilder(
      builder: (context, constraints) =>
          this._fits(context, constraints.maxWidth)
          ? whole
          : Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(list.lead, style: this.style),
                for (final item in list.items)
                  Padding(
                    padding: const EdgeInsets.only(left: Space.s400),
                    child: Text(item, style: this.style),
                  ),
              ],
            ),
    );
  }
}

/// What went wrong, in the error color, or what stands in the way, in the
/// warning color, or a note in a color and with an icon of its own: its
/// `title`, its `lines`, its `note`, and what may be done under them. Its words
/// stay whole: they go under the icon where a column beside it would split
/// one, and one too long even for that shrinks, but not below standard text.
class Callout extends StatelessWidget {
  const Callout({
    super.key,
    this.title,
    this.lines = const [],
    this.note,
    this.after,
    this.button,
    this.children = const [],
    this.bad = true,
    this.color,
    this.icon,
    this.alert = true,
  });

  final String? title;
  final List<String> lines;

  /// A line that may end in a list, which shows an entry to a line where the
  /// whole doesn't fit on one.
  final PreviewNote? note;

  /// What follows, apart from the lines.
  final String? after;

  /// Under the lines: what may be done, by one button.
  final CreditButton? button;

  /// Under the lines: what else may be done.
  final List<Widget> children;

  /// In the error color, else the warning color, unless in [color].
  final bool bad;

  /// Its color, in place of the error or the warning color.
  final Color? color;

  /// Its icon, in place of the warning sign.
  final IconData? icon;

  /// Read out as it shows, as something that just went wrong.
  final bool alert;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final color = this.color ?? (this.bad ? p.error : p.warning);
    final text = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final titleStyle = text.copyWith(
      fontVariations: [context.fonts.weightSemiBold],
    );
    final edge = color.withValues(alpha: 0.4);
    final button = this.button;
    // A button's outline shows on the tint in its color.
    final outlined = OutlinedButton.styleFrom(
      side: BorderSide(color: edge, width: 1.5),
    ).merge(Theme.of(context).outlinedButtonTheme.style);
    return Semantics(
      container: true,
      liveRegion: this.alert,
      child: Container(
        width: double.infinity,
        padding: const EdgeInsets.all(Space.s300),
        decoration: BoxDecoration(
          color: color.withValues(alpha: 0.08),
          borderRadius: BorderRadius.circular(LxRadius.r300),
          border: Border.all(color: edge),
        ),
        child: Marked(
          mark: Padding(
            padding: const EdgeInsets.only(top: 1),
            child: Icon(
              this.icon ?? LxIcons.warning,
              size: 18,
              color: color,
              fill: 1,
            ),
          ),
          width: 18,
          gap: Space.s200,
          shrinks: true,
          fits: (width) =>
              fitsWords(context, width, [
                if (this.title case final title?) (title, titleStyle),
                for (final line in this.lines) (line, text),
                if (this.note case final note?) (note.text, text),
                if (this.after case final after?) (after, text),
              ]) &&
              (button?.fits(context, width) ?? true),
          child: LayoutBuilder(
            builder: (context, constraints) {
              Widget whole(String words, TextStyle style) => Balanced(
                child: Text(
                  words,
                  style: style,
                  textScaler: wordScaler(
                    context,
                    constraints.maxWidth,
                    words,
                    style: style,
                  )?.clamp(minScaleFactor: 1),
                ),
              );
              return Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: Space.s100,
                children: [
                  if (this.title case final title?) whole(title, titleStyle),
                  for (final line in this.lines) whole(line, text),
                  if (this.note case final note?)
                    _Note(note: note, style: text),
                  if (this.after case final after?) ...[
                    if (this.lines.isNotEmpty) const SizedBox.shrink(),
                    whole(after, text),
                  ],
                  if (button != null || this.children.isNotEmpty)
                    OutlinedButtonTheme(
                      data: OutlinedButtonThemeData(style: outlined),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: Space.s100,
                        children: [
                          if (button != null)
                            Padding(
                              padding: const EdgeInsets.only(top: Space.s100),
                              child: button,
                            ),
                          ...this.children,
                        ],
                      ),
                    ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}

/// A spinner and what it waits on.
class BusyLine extends StatelessWidget {
  const BusyLine(this.text, {super.key, this.small = false});

  final String text;
  final bool small;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        const Spinner(),
        const SizedBox(width: Space.s200),
        Flexible(
          child: Text(
            this.text,
            style: context.fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: this.small ? Fonts.size200 : null,
            ),
          ),
        ),
      ],
    );
  }
}

/// Lines, each with a check mark that a screen reader leaves out.
class Checks extends StatelessWidget {
  const Checks({super.key, required this.lines, required this.spacing});

  final List<String> lines;
  final double spacing;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final line = context.fonts.fontUI.copyWith(
      color: p.foreground,
      height: 1.4,
    );
    // A check mark is centered on its line's first row, should it wrap.
    final row =
        MediaQuery.textScalerOf(context).scale(line.fontSize!) * line.height!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: this.spacing,
      children: [
        for (final text in this.lines)
          Marked(
            mark: SizedBox(
              height: row,
              child: Icon(LxIcons.check, size: 18, color: p.success),
            ),
            width: 18,
            gap: Space.s300,
            fits: (width) => fitsWords(context, width, [(text, line)]),
            child: Balanced(child: Text(text, style: line)),
          ),
      ],
    );
  }
}

/// What `builder` makes of the time, built again each second, as for how
/// long something has left.
class Countdown extends StatefulWidget {
  const Countdown({super.key, required this.builder});

  final Widget Function(DateTime now) builder;

  @override
  State<Countdown> createState() => _CountdownState();
}

class _CountdownState extends State<Countdown> {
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

/// Keeps focus on the page as what held it goes: if focus was in `child`
/// as `watch` changed, and the change took it out, it goes to `target`'s
/// first control, or to `target` itself, if any.
class KeepFocus extends StatefulWidget {
  const KeepFocus({
    super.key,
    required this.watch,
    required this.target,
    required this.child,
  });

  /// What changes as what holds focus may go, compared by `==`.
  final Object? watch;
  final FocusNode? Function() target;
  final Widget child;

  @override
  State<KeepFocus> createState() => _KeepFocusState();
}

class _KeepFocusState extends State<KeepFocus> {
  final FocusNode node = FocusNode(canRequestFocus: false, skipTraversal: true);

  @override
  void didUpdateWidget(KeepFocus old) {
    super.didUpdateWidget(old);
    if (old.watch == this.widget.watch || !this.node.hasFocus) return;
    // Once the change is built.
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (!this.mounted || this.node.hasFocus) return;
      if (this.widget.target() case final target?) focusFirst(target);
    });
  }

  @override
  void dispose() {
    this.node.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      Focus(focusNode: this.node, child: this.widget.child);
}

/// `node`, if what it focuses shows; a node keeps its context past that.
FocusNode? onPage(FocusNode? node) =>
    node?.context?.mounted ?? false ? node : null;

/// Focuses the first control in `node`, or `node` itself without one, and
/// brings it into view at once, even if focus moves on, as to a field that
/// takes it as it shows behind a dialog.
void focusFirst(FocusNode node) {
  if (onPage(node) == null) return;
  final first =
      node.traversalDescendants.where((n) => n.canRequestFocus).firstOrNull ??
      node;
  first.requestFocus();
  if (onPage(first)?.context case final context?) reveal(context);
}

/// Brings `context` into view: from below or above, as what closed over it
/// may have been tall, or Tab came round to it from the page's end.
void reveal(BuildContext context) {
  for (final edge in [
    ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
    ScrollPositionAlignmentPolicy.keepVisibleAtStart,
  ]) {
    unawaited(Scrollable.ensureVisible(context, alignmentPolicy: edge));
  }
}

/// Scrolls no further than `context` needs to show, with room under it that
/// keeps it clear of the screen's edge. What is taller than the page shows
/// from its top.
void bringIntoView(BuildContext context) {
  final box = context.findRenderObject()! as RenderBox;
  final under = MediaQuery.viewPaddingOf(context).bottom + Space.s400;
  final page = Scrollable.maybeOf(context)?.position.viewportDimension;
  final height = math.min(box.size.height + under, page ?? double.infinity);
  box.showOnScreen(
    rect: Rect.fromLTWH(0, 0, box.size.width, height),
    duration: MediaQuery.disableAnimationsOf(context)
        ? Duration.zero
        : const Duration(milliseconds: 200),
    curve: Curves.easeOut,
  );
}

/// Brings what takes focus in `child` into view, as a browser does.
class ShowFocus extends StatefulWidget {
  const ShowFocus({super.key, required this.child});

  final Widget child;

  @override
  State<ShowFocus> createState() => _ShowFocusState();
}

class _ShowFocusState extends State<ShowFocus> {
  final FocusNode node = FocusNode(canRequestFocus: false, skipTraversal: true);

  /// What had focus when it last moved, anywhere.
  FocusNode? last;

  @override
  void initState() {
    super.initState();
    FocusManager.instance.addListener(this.moved);
  }

  void moved() {
    final focus = FocusManager.instance.primaryFocus;
    if (focus == this.last) return;
    this.last = focus;
    if (focus == null || !this.node.hasFocus) return;
    void show() {
      final context = onPage(focus)?.context;
      if (context != null && focus.hasPrimaryFocus) reveal(context);
    }

    // Now, before a list drops what a change above it moved off, unless a
    // frame is being laid out; and again once laid out, as what takes focus
    // may be new.
    final scheduler = SchedulerBinding.instance;
    if (scheduler.schedulerPhase != SchedulerPhase.persistentCallbacks) {
      show();
    }
    scheduler
      ..addPostFrameCallback((_) => show())
      ..ensureVisualUpdate();
  }

  @override
  void dispose() {
    FocusManager.instance.removeListener(this.moved);
    this.node.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: this.node,
    // Only a scope in the focus tree, of nothing a screen reader needs.
    includeSemantics: false,
    child: this.widget.child,
  );
}

/// A payment in its button's place, as it goes, of which only the server's
/// word marks it paid: on Stripe's page, opening, open, paid, failed or
/// expired; charged to the wallet, or unconfirmed; or an invoice to pay. Or
/// the portal's page, for the card. "Try again" shows only with `onAgain`.
class PaymentPanel extends StatelessWidget {
  const PaymentPanel({
    super.key,
    this.payment,
    this.portal,
    required this.onCheck,
    required this.onDismiss,
    this.onAgain,
  });

  final PaymentView? payment;
  final PortalView? portal;

  /// "Check for updates" and "Check again".
  final VoidCallback onCheck;

  /// "Cancel", "Close" and "Done".
  final VoidCallback onDismiss;

  /// "Try again" and "New invoice": asks for the same again.
  final VoidCallback? onAgain;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final payment = this.payment;
    final text = context.fonts.fontUI.copyWith(
      color: p.foreground,
      height: 1.4,
    );
    final hint = text.copyWith(color: p.fgSecondary, fontSize: Fonts.size200);
    Widget button(String label, VoidCallback onPressed, [Look? look]) =>
        CreditButton(
          label: label,
          onPressed: onPressed,
          look: look ?? Look.secondary,
          small: true,
        );
    final close = button("Close", this.onDismiss, Look.ghost);
    final again = this.onAgain;

    final List<Widget> shown = switch (payment?.state ?? this.portal) {
      StartingPaymentState() ||
      StartingPortalView() => [BusyLine(startingLine(payment))],
      // The link across, then the wait on one side, and what may be done
      // about it on the other, or on the next line where there is no room.
      ReadyPaymentState(:final url) => [
        CreditButton(
          label: stripeLink(payment),
          onPressed: () => unawaited(openLink(url)),
          look: Look.primary,
          wide: true,
        ),
        Padding(
          padding: const EdgeInsets.only(top: Space.s100),
          child: Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: Space.s200,
            runSpacing: Space.s200,
            children: [
              const BusyLine("Waiting for Stripe…", small: true),
              Buttons(
                children: [
                  button("Check for updates", this.onCheck),
                  button("Cancel", this.onDismiss, Look.ghost),
                ],
              ),
            ],
          ),
        ),
      ],
      ReadyPortalView(:final url) => [
        CreditButton(
          label: stripeLink(null),
          onPressed: () => unawaited(openLink(url)),
          look: Look.primary,
        ),
        Buttons(children: [close]),
      ],
      ChargingPaymentState() => [
        for (final (i, line) in chargingLines(payment!).indexed)
          i == 0 ? BusyLine(line) : Text(line, style: text),
        Text(
          "Your wallet may take a few minutes to respond. You can leave, and "
          "the charge goes on while you're away.",
          style: hint,
        ),
      ],
      UnconfirmedPaymentState(:final cantCheck) => [
        for (final line in unconfirmedLines(cantCheck: cantCheck))
          Text(line, style: text),
        _after(Buttons(children: [button("Check again", this.onCheck), close])),
      ],
      InvoicePaymentState(:final invoice, :final sats, :final expiresAt) => [
        // Centered across, as a code to scan.
        SizedBox(
          width: double.infinity,
          child: Column(
            spacing: Space.s200,
            children: [
              Balanced(
                child: Text(
                  "Pay this invoice from any Lightning wallet.",
                  textAlign: TextAlign.center,
                  style: text,
                ),
              ),
              Text(
                invoiceAmount(payment!, sats),
                textAlign: TextAlign.center,
                style: text,
              ),
              Countdown(
                builder: (now) => Text(
                  "Expires in ${timeLeft(expiresAt, now: now)}",
                  textAlign: TextAlign.center,
                  style: hint.copyWith(
                    fontFeatures: [Fonts.featTabularNumbers],
                  ),
                ),
              ),
              QrCode(data: invoice),
              Text("or", style: hint),
              Buttons(
                alignment: WrapAlignment.center,
                children: [
                  CreditButton(
                    label: "Continue in your wallet",
                    onPressed: () => unawaited(openLink("lightning:$invoice")),
                    look: Look.primary,
                    small: true,
                  ),
                  Builder(
                    builder: (context) => button(
                      "Copy invoice",
                      () => unawaited(
                        copyText(context, invoice, what: "Invoice"),
                      ),
                    ),
                  ),
                ],
              ),
              _after(close),
            ],
          ),
        ),
      ],
      PaidPaymentState() => [
        Text(paidWords(payment!), style: text),
        _after(button("Done", this.onDismiss)),
      ],
      FailedPaymentState(:final error) || FailedPortalView(:final error) => [
        Callout(lines: [error.message]),
        _after(
          Buttons(
            children: [
              ?again == null ? null : button("Try again", again),
              close,
            ],
          ),
        ),
      ],
      ExpiredPaymentState() => [
        Text(expiredLine(payment!), style: text),
        _after(
          Buttons(
            children: [
              ?again == null
                  ? null
                  : button(
                      payment.method == PayMethod.invoice
                          ? "New invoice"
                          : "Try again",
                      again,
                    ),
              close,
            ],
          ),
        ),
      ],
      _ => const [],
    };
    return Semantics(
      liveRegion: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Space.s200,
        children: shown,
      ),
    );
  }

  /// Buttons under what a payment came to, apart from its words.
  static Widget _after(Widget buttons) => Padding(
    padding: const EdgeInsets.only(top: Space.s200),
    child: buttons,
  );
}
