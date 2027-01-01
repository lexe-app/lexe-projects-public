// The Payment methods panel: each card or wallet, what it pays for, and a
// way to disconnect or manage it, or to connect it again; then a way to add
// one. The web's `credits/MethodsPanel.svelte`.
// Where the app takes no payment, as on iOS, the methods and how they stand
// show, and a wallet disconnects, but nothing adds, manages or connects one.

import 'dart:async' show unawaited;
import 'dart:math' as math;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddCardIntent,
        CheckPaymentIntent,
        CreditsView,
        ExpiredWalletStanding,
        OpenPortalIntent,
        PastedConnectHow,
        ReadyWalletStanding,
        RemoveWalletCreditsChange,
        RemoveWalletIntent,
        RevokedWalletStanding,
        WalletView;
import 'package:flutter/material.dart';
import 'package:lexe_bot/credits.dart'
    show
        AgainFlow,
        AgainPaste,
        Method,
        againHow,
        chooserRows,
        connectHint,
        disconnectConfirm,
        methodsOf,
        noMethodsLine,
        uses,
        walletLines,
        walletSummary;
import 'package:lexe_bot/places.dart' show Place, Places, placesOf;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/chooser.dart' show Chooser, LegendAs;
import 'package:lexe_bot/widget/components.dart'
    show Balanced, Marked, WholeWords, confirmForGood, fitsWords, takesPayment;
import 'package:lexe_bot/widget/payment.dart'
    show Buttons, CreditButton, KeepFocus, Look, PaymentPanel, onPage;
import 'package:lexe_bot/widget/wallet_connect.dart' show WalletConnect;

/// The payment methods: each card or wallet, what it pays for, and a way to
/// disconnect or manage it, or to connect it again; then a way to add one.
class MethodsPanel extends StatefulWidget {
  const MethodsPanel({
    super.key,
    required this.store,
    required this.credits,
    this.end = 0,
  });

  final ClientStore store;
  final CreditsView credits;

  /// The room under the last line.
  final double end;

  @override
  State<MethodsPanel> createState() => _MethodsPanelState();
}

class _MethodsPanelState extends State<MethodsPanel> {
  /// The row acted on last, by its place in the list, or [Place.add]: what
  /// shows under it, or its first button, takes focus back.
  Object? actedOn;

  /// "Add" was pressed, so that its chooser takes focus.
  bool opened = false;

  /// "Add a payment method"; and each row's "Connect again", its other
  /// button, and what shows under it, by its key.
  final FocusNode addButton = FocusNode();
  final Map<String, FocusNode> againButtons = {};
  final Map<String, FocusNode> rowButtons = {};
  final Map<String, FocusNode> unders = {};

  Places get places => placesOf(this.widget.store);

  @override
  void dispose() {
    this.addButton.dispose();
    for (final node in [
      ...this.againButtons.values,
      ...this.rowButtons.values,
      ...this.unders.values,
    ]) {
      node.dispose();
    }
    super.dispose();
  }

  /// Disconnects `method`, the `at`th, once confirmed, saying first if the
  /// plan then ends.
  Future<void> disconnect(Method method, WalletView wallet, int at) async {
    final (:title, :body) = disconnectConfirm(this.widget.credits, method);
    final sure = await confirmForGood(
      this.context,
      title: title,
      body: body,
      action: "Disconnect",
    );
    if (!sure || !this.mounted) return;
    this.actedOn = at;
    final credits = this.widget.credits;
    if (this.places.flowIn(Place.wallet(wallet.id), credits) != null ||
        this.places.pasting == wallet.id) {
      this.closeAgain();
    }
    this.widget.store.dispatch(RemoveWalletIntent(id: wallet.id));
  }

  /// "Connect again" on the `at`th row: a flow's wallet starts it; a pasted
  /// one's asks for the string.
  void again(WalletView wallet, int at) {
    this.actedOn = at;
    switch (againHow(wallet)) {
      case AgainFlow(:final how):
        this.places.connectWallet(
          Place.wallet(wallet.id),
          how,
          replaces: wallet.id,
        );
      case AgainPaste():
        this.places.paste(wallet.id);
    }
  }

  void closeAgain() {
    this.places
      ..paste(null)
      ..dismissFlow();
  }

  /// Ends the flow under a row: a pasted wallet's goes back to its wallets,
  /// as its "Try again" asks; a flow's wallet's closes.
  void dismissAgain(WalletView wallet) {
    if (this.places.pasting == wallet.id) {
      this.places.dismissFlow();
    } else {
      this.closeAgain();
    }
  }

  /// Stripe's page for the card, the `at`th, under its row.
  void manage(int at) {
    this.actedOn = at;
    this.places.pay(const OpenPortalIntent());
  }

  void add() {
    this.actedOn = Place.add;
    this.opened = true;
    this.places.openChooser(Place.add);
  }

  /// What takes focus that went with what changed: what shows under the row
  /// acted on, or its first button, or the next row's in its place, or else
  /// "Add"; an open chooser keeps it.
  FocusNode? refocus(List<String> keys, {required bool adding}) {
    final at = this.actedOn;
    if (at == Place.add) return adding ? null : this.addButton;
    if (at is! int || keys.isEmpty) return onPage(this.addButton);
    final key = keys[at.clamp(0, keys.length - 1)];
    return onPage(this.unders[key]) ??
        onPage(this.againButtons[key]) ??
        onPage(this.rowButtons[key]) ??
        onPage(this.addButton);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: this.places,
    builder: (context, _) => this.panel(context),
  );

  Widget panel(BuildContext context) {
    final p = LxPalette.of(context);
    final credits = this.widget.credits;
    final places = this.places;
    final methods = methodsOf(credits);
    final adding = takesPayment && places.isOpen(Place.add, credits);
    // Without a way to add one, none shows.
    final canAdd =
        takesPayment && chooserRows(credits, onlyNew: true).isNotEmpty;
    final keys = [for (final method in methods) method.key];
    final end = this.widget.end;

    return KeepFocus(
      watch: (credits, adding, places.pasting),
      target: () => this.refocus(keys, adding: adding),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: Space.s400),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (methods.isEmpty)
              Padding(
                padding: EdgeInsets.only(bottom: adding || canAdd ? 0 : end),
                child: Balanced(
                  child: Text(
                    noMethodsLine(credits),
                    style: context.fonts.fontUI.copyWith(color: p.fgSecondary),
                  ),
                ),
              )
            else
              for (final (at, method) in methods.indexed)
                this.row(
                  context,
                  method,
                  at,
                  end: adding || canAdd || at < methods.length - 1 ? null : end,
                ),
            if (adding || canAdd)
              Padding(
                padding: EdgeInsets.only(
                  top: Space.s200,
                  bottom: math.max(0, end - CreditButton.tapRoom(context)),
                ),
                child: adding
                    ? Chooser(
                        places: places,
                        credits: credits,
                        place: Place.add,
                        legend: "Add a payment method",
                        legendAs: LegendAs.hidden,
                        onlyNew: true,
                        picked: null,
                        label: (_) => "Continue to Stripe",
                        focus: this.opened,
                        act: (_) => places.startPayment(
                          Place.add,
                          const AddCardIntent(),
                        ),
                        onCancel: () => places.close(Place.add),
                      )
                    : Align(
                        alignment: Alignment.centerLeft,
                        child: CreditButton(
                          label: "Add a payment method",
                          icon: LxIcons.add,
                          onPressed: this.add,
                          focusNode: this.addButton,
                        ),
                      ),
              ),
          ],
        ),
      ),
    );
  }

  /// A method's row: its icon, its name and what it pays for, what it is
  /// and how it stands, and its buttons, beside its words, or under them on
  /// a phone; then under it, Stripe's page for the card, or a wallet's flow.
  /// A rule closes it, or the room `end` if it ends the panel.
  Widget row(
    BuildContext context,
    Method method,
    int at, {
    required double? end,
  }) {
    final p = LxPalette.of(context);
    final credits = this.widget.credits;
    final places = this.places;
    final wallet = method.wallet;
    final small = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      fontSize: Fonts.size200,
      height: 1.4,
    );
    final button = this.rowButtons.putIfAbsent(method.key, FocusNode.new);

    /// What the row says under its name.
    final List<String> lines;
    final List<Widget> words;
    final List<CreditButton> buttons;
    Widget? under;
    if (wallet == null) {
      lines = ["Card, through Stripe"];
      words = [for (final line in lines) Text(line, style: small)];
      final portal = credits.portal;
      buttons = [
        if (takesPayment && portal == null)
          CreditButton(
            label: "Manage on Stripe",
            onPressed: () => this.manage(at),
            look: Look.ghost,
            small: true,
            focusNode: button,
          ),
      ];
      if (portal != null) {
        under = PaymentPanel(
          portal: portal,
          onCheck: () => this.widget.store.dispatch(const CheckPaymentIntent()),
          onDismiss: places.dismissPayment,
          onAgain: () => this.manage(at),
        );
      }
    } else {
      final place = Place.wallet(wallet.id);
      final flow = places.flowIn(place, credits);
      final connecting = flow != null || places.pasting == wallet.id;
      final removing = switch (credits.changing) {
        RemoveWalletCreditsChange(:final id) => id == wallet.id,
        _ => false,
      };
      // What stops it paying reads as a warning; when it ends doesn't.
      final ends =
          wallet.expiresAt != null && wallet.standing is! ExpiredWalletStanding;
      final warns = wallet.standing is! ReadyWalletStanding;
      final summary = walletSummary(wallet);
      final stands = walletLines(wallet);
      lines = [summary, ...stands];
      words = [
        _Summary(summary, style: small),
        for (final (i, line) in stands.indexed)
          Balanced(
            child: Text(
              line,
              style: warns && !(ends && i == 0)
                  ? small.copyWith(color: p.fgWarning)
                  : small,
            ),
          ),
      ];
      // "Connect again" while its connection can't pay: not for a charge
      // that failed, which a new connection wouldn't help.
      final again =
          takesPayment &&
          credits.can.connectWallet &&
          !connecting &&
          switch (wallet.standing) {
            RevokedWalletStanding() || ExpiredWalletStanding() => true,
            _ => false,
          };
      buttons = [
        if (again)
          CreditButton(
            label: "Connect again",
            onPressed: removing ? null : () => this.again(wallet, at),
            small: true,
            focusNode: this.againButtons.putIfAbsent(method.key, FocusNode.new),
          ),
        CreditButton(
          label: "Disconnect",
          onPressed: () => unawaited(this.disconnect(method, wallet, at)),
          look: Look.ghost,
          small: true,
          busy: removing,
          focusNode: button,
        ),
      ];
      if (connecting && takesPayment) {
        under = Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Space.s200,
          children: [
            WalletConnect(
              panel: flow,
              hint: connectHint(credits),
              onConnect: (how) =>
                  places.connectWallet(place, how, replaces: wallet.id),
              onPaste: (uri, nwc) => places.connectWallet(
                place,
                PastedConnectHow(uri: uri, wallet: nwc),
                replaces: wallet.id,
              ),
              onDismiss: () => this.dismissAgain(wallet),
            ),
            if (flow == null)
              Buttons(
                children: [
                  CreditButton(
                    label: "Cancel",
                    onPressed: this.closeAgain,
                    look: Look.ghost,
                    small: true,
                  ),
                ],
              ),
          ],
        );
      }
    }

    final nameStyle = context.fonts.fontUI.copyWith(
      color: p.foreground,
      fontVariations: [context.fonts.weightMedium],
    );
    final name = Wrap(
      spacing: Space.s200,
      runSpacing: Space.s100,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        WholeWords(method.name, style: nameStyle),
        for (final use in uses(credits, method)) _Pill(use),
      ],
    );
    final text = MergeSemantics(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 2,
        children: [name, ...words],
      ),
    );
    final icon = Padding(
      padding: const EdgeInsets.only(top: 1),
      child: Icon(
        wallet == null ? LxIcons.card : LxIcons.wallet,
        size: 20,
        color: p.fgSecondary,
      ),
    );
    // What ends the panel may have tap room of its own under it.
    final own = buttons.isNotEmpty && under == null
        ? CreditButton.tapRoom(context, small: true)
        : 0.0;

    /// Whether `width` holds each word of the row whole.
    bool fits(double width) =>
        fitsWords(context, width, [
          (method.name, nameStyle),
          for (final line in lines) (line, small),
        ]) &&
        fitsWords(context, width - _Pill.padding * 2, [
          for (final use in uses(credits, method)) (use, _Pill.style(context)),
        ]) &&
        buttons.every((button) => button.fits(context, width));

    return Container(
      padding: EdgeInsets.only(
        top: Space.s300,
        bottom: end == null ? Space.s300 : math.max(0, end - own),
      ),
      decoration: BoxDecoration(
        border: end == null
            ? Border(bottom: BorderSide(color: p.border))
            : null,
      ),
      child: LayoutBuilder(
        builder: (context, constraints) {
          // On a phone, the buttons go under the words.
          final narrow = constraints.maxWidth < 480;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Space.s200,
            children: [
              Marked(
                mark: icon,
                width: 20,
                gap: Space.s300,
                fits: (width) => !narrow || fits(width),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: Space.s300,
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: Space.s100,
                        children: [
                          text,
                          if (narrow && buttons.isNotEmpty)
                            Buttons(children: buttons),
                        ],
                      ),
                    ),
                    if (!narrow && buttons.isNotEmpty)
                      ConstrainedBox(
                        constraints: BoxConstraints(
                          maxWidth: constraints.maxWidth * 0.6,
                        ),
                        child: Buttons(
                          alignment: WrapAlignment.end,
                          children: buttons,
                        ),
                      ),
                  ],
                ),
              ),
              if (under != null)
                Padding(
                  // Stripe's page by the card's name; a wallet's flow across
                  // the row.
                  padding: EdgeInsets.only(
                    left: wallet == null ? 20 + Space.s300 : 0,
                    bottom: Space.s100,
                  ),
                  child: Focus(
                    focusNode: this.unders.putIfAbsent(
                      method.key,
                      () => FocusNode(skipTraversal: true),
                    ),
                    child: under,
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}

/// A wallet's summary in two halves, each whole, where a line fits one, and
/// the dot by the first, where it breaks.
class _Summary extends StatelessWidget {
  const _Summary(this.text, {required this.style});

  final String text;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final halves = this.text
        .split(" · ")
        .map((part) => part.replaceAll(" ", "\u00a0"))
        .join("\u00a0· ");
    return LayoutBuilder(
      builder: (context, room) => Text(
        fitsWords(context, room.maxWidth, [(halves, this.style)])
            ? halves
            : this.text,
        style: this.style,
      ),
    );
  }
}

/// Names what a method pays for with `Plan` or `Credit purchases`.
class _Pill extends StatelessWidget {
  const _Pill(this.text);

  final String text;

  static const double padding = Space.s200;

  static TextStyle style(BuildContext context) => context.fonts.fontUI.copyWith(
    color: LxPalette.of(context).fgSecondary,
    fontSize: Fonts.size100,
    fontVariations: [context.fonts.weightMedium],
  );

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: _Pill.padding,
        vertical: 2,
      ),
      decoration: BoxDecoration(
        color: p.foreground.withValues(alpha: 0.06),
        borderRadius: BorderRadius.circular(LxRadius.r400),
      ),
      child: Text(this.text, style: _Pill.style(context)),
    );
  }
}
