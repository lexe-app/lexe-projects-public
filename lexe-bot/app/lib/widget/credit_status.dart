import 'dart:math' show max;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart'
    show
        BoxHitTestResult,
        ContainerBoxParentData,
        ContainerRenderObjectMixin,
        PaintingContext,
        RenderBoxContainerDefaultsMixin,
        RenderObjectVisitor;
import 'package:lexe_bot/credits_simple.dart'
    show balanceLine, cloudComputerNotice, composerLimit, refillLine;
import 'package:lexe_bot/route/credits.dart' show openCreditEmail, openCredits;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart' show isDesktop, seconds;
import 'package:lexe_bot/widget/payment.dart' show CreditButton, Look;

/// Gives the summary that bars chat. A spent computer only bars it on Cloud.
rs.CreditsSummary? blockedCredits(rs.CreditsView? credits, rs.HomeView? home) {
  final summary = credits?.summary;
  return switch (summary?.standing) {
    rs.OutCreditsStanding(:final why)
        when why != rs.WhyOut.computerSpent ||
            home?.kind == rs.HomeKind.cloud =>
      summary,
    _ => null,
  };
}

/// Whether chat can show the spent notice for a Cloud computer still present.
bool cloudComputerSpent(rs.HomeView? home, rs.CreditsSummary? summary) =>
    home?.kind == rs.HomeKind.cloud &&
    home?.state is! rs.NoComputerHomeState &&
    summary?.computerSpent == true;

/// The composer and its balance link. The balance keeps room above the draft.
class CreditStatus extends StatelessWidget {
  const CreditStatus({
    super.key,
    required this.summary,
    required this.store,
    required this.composer,
    this.maxLinesWithRefill,
    this.yields = false,
  });

  final rs.CreditsSummary summary;
  final ClientStore store;

  /// The composer below the balance, which can scroll when space is tight.
  final Widget composer;

  /// Shows the balance alone if the refill would exceed this line count.
  final int? maxLinesWithRefill;

  /// Hides the balance where it would cut the composer.
  final bool yields;

  static const _padding = EdgeInsets.symmetric(horizontal: Space.s200);
  static const _target = 44.0;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final p = LxPalette.of(context);
      final amount = balanceLine(this.summary);
      final low = this.summary.standing is rs.LowCreditsStanding;
      final amountSpan = TextSpan(
        text: amount,
        style: TextStyle(
          color: low ? p.fgWarning : p.foreground,
          fontVariations: [Fonts.weightSemiBold],
        ),
      );
      final style = Fonts.fontUI.copyWith(
        inherit: false,
        color: p.fgSecondary,
        fontSize: Fonts.size200,
      );
      final width = max(0.0, constraints.maxWidth - _padding.horizontal);
      TextPainter paint(TextSpan span, {int? maxLines}) => TextPainter(
        text: TextSpan(style: style, children: [span]),
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
        locale: Localizations.maybeLocaleOf(context),
        maxLines: maxLines,
        ellipsis: maxLines == null ? null : "…",
      )..layout(maxWidth: width);
      TextSpan span(String? refill, {bool stacked = false}) => TextSpan(
        children: [
          amountSpan,
          if (refill != null)
            TextSpan(text: stacked ? "\n$refill" : " · $refill"),
        ],
      );

      final painter = paint(span(null));
      final amountHeight = max(_target, painter.height.ceilToDouble());
      final shortenedLines = painter.computeLineMetrics().length + 1;
      painter.dispose();
      return _CreditComposer(
        amountHeight: amountHeight,
        yields: this.yields,
        children: [
          LayoutBuilder(
            builder: (context, room) => Align(
              alignment: AlignmentDirectional.centerStart,
              heightFactor: 1,
              child: TextButton(
                style: TextButton.styleFrom(
                  alignment: AlignmentDirectional.centerStart,
                  minimumSize: const Size.square(_target),
                  padding: _padding,
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  visualDensity: VisualDensity.standard,
                ),
                onPressed: () => openCredits(context, this.store),
                child: ListenableBuilder(
                  listenable: seconds,
                  builder: (context, _) {
                    final refill = refillLine(
                      this.summary,
                      keepDateTimeTogether: true,
                    );
                    var shown = span(refill);
                    int? maxLines;
                    if (refill != null) {
                      var full = paint(shown);
                      if (full.maxIntrinsicWidth > width) {
                        full.dispose();
                        shown = span(refill, stacked: true);
                        full = paint(shown);
                      }
                      final lineLimit = this.maxLinesWithRefill;
                      if (lineLimit != null &&
                          full.computeLineMetrics().length > lineLimit) {
                        shown = span(null);
                      } else if (full.height > room.maxHeight) {
                        final shorter = paint(shown, maxLines: shortenedLines);
                        if (shorter.height <= room.maxHeight) {
                          maxLines = shortenedLines;
                        } else {
                          shown = span(null);
                        }
                        shorter.dispose();
                      }
                      full.dispose();
                    }
                    final spokenRefill = refill?.replaceAll("\u00a0", " ");
                    return Text.rich(
                      shown,
                      style: style,
                      maxLines: maxLines,
                      overflow: maxLines == null ? null : TextOverflow.ellipsis,
                      semanticsLabel: spokenRefill == null
                          ? "$amount."
                          : "$amount, ${spokenRefill[0].toLowerCase()}"
                                "${spokenRefill.substring(1)}.",
                    );
                  },
                ),
              ),
            ),
          ),
          SingleChildScrollView(
            primary: false,
            reverse: true,
            physics: const _ComposerScrollPhysics(),
            child: this.composer,
          ),
        ],
      );
    },
  );
}

/// Keeps the controls by the keyboard as the draft field follows its caret.
/// A user can still scroll a tall composer.
class _ComposerScrollPhysics extends ScrollPhysics {
  const _ComposerScrollPhysics({super.parent});

  @override
  bool get allowImplicitScrolling => false;

  @override
  _ComposerScrollPhysics applyTo(ScrollPhysics? ancestor) =>
      _ComposerScrollPhysics(parent: this.buildParent(ancestor));
}

/// Lays out the credit amount, optional refill, and composer in that order.
class _CreditComposer extends MultiChildRenderObjectWidget {
  const _CreditComposer({
    required this.amountHeight,
    required this.yields,
    required super.children,
  });

  final double amountHeight;
  final bool yields;

  @override
  _RenderCreditComposer createRenderObject(BuildContext context) =>
      _RenderCreditComposer(this.amountHeight, this.yields);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderCreditComposer renderObject,
  ) => renderObject
    ..amountHeight = this.amountHeight
    ..yields = this.yields;
}

/// Stores each credit composer child's offset and links to its siblings.
class _CreditComposerData extends ContainerBoxParentData<RenderBox> {}

/// Gives the composer the space after the amount. The refill uses any room
/// left after the composer has laid out.
class _RenderCreditComposer extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _CreditComposerData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _CreditComposerData> {
  _RenderCreditComposer(this._amountHeight, this._yields);

  double _amountHeight;
  bool _yields;

  /// Whether the amount gave its room to the composer.
  bool _hidden = false;

  set amountHeight(double value) {
    if (this._amountHeight == value) return;
    this._amountHeight = value;
    this.markNeedsLayout();
  }

  set yields(bool value) {
    if (this._yields == value) return;
    this._yields = value;
    this.markNeedsLayout();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _CreditComposerData) {
      child.parentData = _CreditComposerData();
    }
  }

  @override
  void performLayout() {
    final constraints = this.constraints;
    final width = BoxConstraints.tightFor(width: constraints.maxWidth);
    final status = this.firstChild!;
    final composer = this.lastChild!;
    final beside = max(0.0, constraints.maxHeight - this._amountHeight);
    composer.layout(
      width.copyWith(maxHeight: this._yields ? constraints.maxHeight : beside),
      parentUsesSize: true,
    );
    final hidden = this._hidden = composer.size.height > beside;
    status.layout(
      hidden
          ? width
          : width.copyWith(
              maxHeight: constraints.maxHeight - composer.size.height,
            ),
      parentUsesSize: true,
    );
    final statusHeight = hidden ? 0.0 : status.size.height;
    (composer.parentData! as _CreditComposerData).offset = Offset(
      0,
      statusHeight,
    );
    this.size = constraints.constrain(
      Size(constraints.maxWidth, statusHeight + composer.size.height),
    );
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    if (!this._hidden) return this.defaultPaint(context, offset);
    context.paintChild(this.lastChild!, offset);
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      this._hidden
      // The composer then starts where this box does.
      ? this.lastChild!.hitTest(result, position: position)
      : this.defaultHitTestChildren(result, position: position);

  @override
  void visitChildrenForSemantics(RenderObjectVisitor visitor) {
    if (!this._hidden) visitor(this.firstChild!);
    visitor(this.lastChild!);
  }
}

/// Announces why the composer is blocked and offers the next credit action.
class CreditLimit extends StatelessWidget {
  const CreditLimit({
    super.key,
    required this.summary,
    required this.store,
    this.onStop,
  });

  final rs.CreditsSummary summary;
  final ClientStore store;

  /// Stops a turn that can still run while composing is blocked.
  final VoidCallback? onStop;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final action = this.summary.action;
    final label = switch (action) {
      rs.CreditsAction.seePlan => "See plan",
      rs.CreditsAction.buyCredits => "Buy credits",
      rs.CreditsAction.reviewPayment => "Review payment",
      rs.CreditsAction.addEmail => "Add email",
      rs.CreditsAction.none => null,
    };
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(Space.s300),
      decoration: BoxDecoration(
        border: Border.all(color: p.border),
        borderRadius: BorderRadius.circular(LxRadius.r300),
      ),
      child: OverflowBar(
        alignment: MainAxisAlignment.spaceBetween,
        overflowAlignment: OverflowBarAlignment.start,
        spacing: Space.s200,
        overflowSpacing: Space.s200,
        children: [
          ListenableBuilder(
            listenable: seconds,
            builder: (context, _) => Semantics(
              liveRegion: true,
              child: Text(
                composerLimit(this.summary),
                style: Fonts.fontUI.copyWith(color: p.foreground),
              ),
            ),
          ),
          if (label != null || this.onStop != null)
            Wrap(
              spacing: Space.s200,
              runSpacing: Space.s200,
              children: [
                if (label != null)
                  CreditButton(
                    label: label,
                    look: this.onStop == null ? Look.primary : Look.secondary,
                    onPressed: () => action == rs.CreditsAction.addEmail
                        ? openCreditEmail(context, this.store)
                        : openCredits(context, this.store, action: action),
                  ),
                if (this.onStop case final stop?)
                  CreditButton(
                    label: "Stop",
                    icon: LxIcons.stop,
                    onPressed: stop,
                  ),
              ],
            ),
        ],
      ),
    );
  }
}

/// Announces that a Cloud chat can continue without its spent computer.
class CloudComputerNotice extends StatelessWidget {
  const CloudComputerNotice({
    super.key,
    required this.store,
    required this.showPlan,
    this.welcomeAlign,
  });

  final ClientStore store;

  /// Whether this account can see a plan offer.
  final bool showPlan;

  /// Stacks the action below the lead when aligned to a new chat's welcome.
  final TextAlign? welcomeAlign;

  @override
  Widget build(BuildContext context) {
    final align = this.welcomeAlign;
    final children = [
      Semantics(
        container: true,
        liveRegion: true,
        child: Text(
          cloudComputerNotice,
          textAlign: align,
          style: Fonts.fontUI.copyWith(
            color: LxPalette.of(context).fgSecondary,
            fontSize: align == null ? Fonts.size200 : Fonts.size300,
            height: align == null ? null : 1.4,
          ),
        ),
      ),
      if (this.showPlan)
        CreditButton(
          label: "See plan",
          small: isDesktop,
          onPressed: () => openCredits(
            context,
            this.store,
            action: rs.CreditsAction.seePlan,
          ),
        ),
    ];
    if (align != null) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: align == TextAlign.center
            ? CrossAxisAlignment.center
            : CrossAxisAlignment.start,
        spacing: Space.s200,
        children: children,
      );
    }
    return SizedBox(
      width: double.infinity,
      child: OverflowBar(
        alignment: MainAxisAlignment.spaceBetween,
        overflowAlignment: OverflowBarAlignment.start,
        spacing: Space.s200,
        overflowSpacing: Space.s200,
        children: children,
      ),
    );
  }
}
