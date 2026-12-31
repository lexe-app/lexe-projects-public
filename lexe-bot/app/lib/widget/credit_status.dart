import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:lexe_bot/credits_simple.dart'
    show balanceLine, cloudComputerNotice, composerLimit, refillLine;
import 'package:lexe_bot/route/credits.dart' show openCreditEmail, openCredits;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart' show isDesktop, seconds;
import 'package:lexe_bot/widget/payment.dart' show CreditButton;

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

/// The composer's balance and refill link, read as one sentence.
class CreditStatus extends StatelessWidget {
  const CreditStatus({super.key, required this.summary, required this.store});

  final rs.CreditsSummary summary;
  final ClientStore store;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final amount = balanceLine(this.summary);
    final low = this.summary.standing is rs.LowCreditsStanding;
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: TextButton(
        style: TextButton.styleFrom(
          alignment: AlignmentDirectional.centerStart,
          minimumSize: const Size(44, 44),
          padding: const EdgeInsets.symmetric(horizontal: Space.s200),
        ),
        onPressed: () => openCredits(context, this.store),
        child: ListenableBuilder(
          listenable: seconds,
          builder: (context, _) {
            final refill = refillLine(this.summary);
            return Text.rich(
              TextSpan(
                children: [
                  TextSpan(
                    text: amount,
                    style: TextStyle(
                      color: low ? p.fgWarning : p.foreground,
                      fontVariations: [Fonts.weightSemiBold],
                    ),
                  ),
                  if (refill != null) TextSpan(text: " · $refill"),
                ],
              ),
              semanticsLabel: refill == null
                  ? "$amount."
                  : "$amount, ${refill[0].toLowerCase()}${refill.substring(1)}.",
              style: Fonts.fontUI.copyWith(
                color: p.fgSecondary,
                fontSize: Fonts.size200,
              ),
            );
          },
        ),
      ),
    );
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
