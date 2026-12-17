// Where a payment, or a flow that connects a wallet, shows: in the place
// that started it, which the app keeps while it lasts, so that coming back
// to the credit page, or the new chat's, shows it there, its chooser open.
// The core keeps one payment and one flow; where it doesn't say from where,
// as after a restart, each shows by what it is for. The web's
// `credits/places.svelte.ts`.
//
// And what follows them, wherever the user is: a payment paid is said and
// goes, as does a "Retry now" that failed, which the plan's card says; a
// change of the plan's method is said once it holds; a wallet connected
// from a chooser is then picked in it; and Stripe's page, asked for by a
// tap, opens in the system browser once it comes.

import 'dart:async' show StreamController, unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChargingPaymentState,
        ConnectHow,
        ConnectView,
        ConnectWalletIntent,
        ConnectedConnectState,
        CreditsView,
        DismissConnectIntent,
        DismissPaymentIntent,
        FailedPaymentState,
        Intent,
        InvoicePaymentState,
        LockedSessionView,
        PaidPaymentState,
        PayWith,
        PaymentPurpose,
        PaymentView,
        PlanMethodCreditsChange,
        ReadyPaymentState,
        ReadySessionView,
        RecoveryCodeSessionView,
        SetPlanMethodIntent,
        SignedOutSessionView,
        StartingPaymentState,
        UnconfirmedPaymentState;
import 'package:flutter/foundation.dart' show ChangeNotifier;
import 'package:lexe_bot/credits.dart'
    show FlowPanel, flowPanel, keyOf, opensStripe, paidWords, stripeUrl;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/markdown.dart' show openLink;

/// The places on the page that pay or connect: the plan's chooser, its
/// "Retry now", extra credits' chooser, the payment methods' "Add", or a
/// wallet's "Connect again", by its id.
abstract final class Place {
  static const plan = "plan";
  static const retry = "retry";
  static const extra = "extra";
  static const add = "add";

  static String wallet(int id) => "wallet:$id";
}

/// The places of `store`'s account, made as the app starts.
Places placesOf(ClientStore store) => _places[store] ??= Places._(store);

final Expando<Places> _places = Expando();

class Places extends ChangeNotifier {
  Places._(this.store) {
    this.store.credits.addListener(this._follow);
    this.store.session.addListener(this._forgetAccountGone);
    this._forgetAccountGone();
  }

  final ClientStore store;

  /// The choosers open, which leaving the page leaves open.
  final Set<String> open = {};

  /// Each chooser's pick, by its place, as a row's key.
  final Map<String, String> picks = {};

  /// Where the payment last started was, and what asked for it.
  ({String place, Intent intent})? payment;

  /// Where the flow last started was.
  String? flow;

  /// The wallet, by its id, whose row asks for a string that connects it
  /// again.
  int? pasting;

  /// "Retry now" failed just now, which the plan's card says.
  bool tried = false;

  /// The amount typed for extra credits, while their chooser is open.
  String? dollars;

  /// What the user should hear of, for a moment: a payment paid, a method
  /// changed.
  Stream<String> get said => this._said.stream;
  final StreamController<String> _said = StreamController.broadcast();

  /// A tap asked for Stripe's page, which opens once it comes.
  bool _stripe = false;

  /// The plan's method a change asked for, until the change ends.
  ({PayWith by, bool seen})? _changing;

  /// Whether the payment the follower ended last is still the core's.
  bool _ended = false;

  /// Whether the flow the follower ended last is still the core's.
  bool _connected = false;

  /// The account whose places these are.
  String? _account;

  CreditsView? get _credits => this.store.credits.value;

  /// Forgets every place once the account's session on this device ends, as
  /// the store forgets its drafts.
  void _forgetAccountGone() {
    final session = this.store.session.value;
    final kept = this._account;
    this._account = switch (session) {
      SignedOutSessionView() => null,
      ReadySessionView(:final account) => account.number,
      LockedSessionView(:final account) ||
      RecoveryCodeSessionView(:final account) => account,
      _ => kept,
    };
    final gone = switch (session) {
      SignedOutSessionView() || RecoveryCodeSessionView() => true,
      _ => kept != null && this._account != kept,
    };
    if (!gone) return;
    this.open.clear();
    this.picks.clear();
    this.payment = null;
    this.flow = null;
    this.pasting = null;
    this.tried = false;
    this.dollars = null;
    this._stripe = false;
    this._changing = null;
    this._ended = false;
    this._connected = false;
    this.notifyListeners();
  }

  /// Where `payment` was started, or else where what it is for shows.
  String _placeOfPayment(PaymentView payment) =>
      this.payment?.place ??
      switch (payment.purpose) {
        PaymentPurpose.plan => Place.plan,
        PaymentPurpose.topUp => Place.extra,
        PaymentPurpose.card => Place.add,
      };

  /// Whether the follower ends `payment`, as the core is yet to read: paid,
  /// or failed as "Retry now"'s, which the plan's card says.
  bool _ending(PaymentView payment) =>
      payment.state is PaidPaymentState ||
      (payment.state is FailedPaymentState &&
          this._placeOfPayment(payment) == Place.retry);

  /// Where the payment shows, if one does.
  String? paymentPlace(CreditsView credits) => switch (credits.payment) {
    final payment? when !this._ending(payment) => this._placeOfPayment(payment),
    _ => null,
  };

  /// The payment, if it shows in `place`.
  PaymentView? paymentIn(String place, CreditsView credits) =>
      this.paymentPlace(credits) == place ? credits.payment : null;

  /// Where `connect` was started, or else where it shows: a wallet it
  /// connects again shows it by its row, and any other by the way to add
  /// one.
  String _placeOfFlow(ConnectView connect) =>
      this.flow ??
      switch (connect.replaces) {
        final id? => Place.wallet(id),
        null => Place.add,
      };

  /// Where the flow shows, if one does, until it connects.
  String? flowPlace(CreditsView credits) => switch (credits.connect) {
    final connect? when connect.state is! ConnectedConnectState =>
      this._placeOfFlow(connect),
    _ => null,
  };

  /// The flow's panel, if the flow shows in `place`.
  FlowPanel? flowIn(String place, CreditsView credits) {
    final connect = credits.connect;
    if (connect == null || this.flowPlace(credits) != place) return null;
    return flowPanel(connect, credits.offer);
  }

  /// Whether `place`'s chooser is open: as asked, or for what shows in it.
  bool isOpen(String place, CreditsView credits) =>
      this.open.contains(place) ||
      this.paymentPlace(credits) == place ||
      this.flowPlace(credits) == place;

  /// Opens `place`'s chooser.
  void openChooser(String place) {
    this.open.add(place);
    this.notifyListeners();
  }

  /// Picks row `key` in `place`'s chooser.
  void pick(String place, String key) {
    this.picks[place] = key;
    this.notifyListeners();
  }

  /// Sets the amount typed for extra credits.
  void setDollars(String? dollars) {
    this.dollars = dollars;
    this.notifyListeners();
  }

  /// Asks for `intent` from `place`, where its payment then shows. One
  /// waiting on the user, on Stripe's page or an invoice, gives way to it;
  /// one waiting on the core or a wallet doesn't, as the core would refuse
  /// it.
  void startPayment(String place, Intent intent) {
    final credits = this._credits;
    if (credits == null) return;
    switch (credits.payment?.state) {
      case StartingPaymentState() ||
          ChargingPaymentState() ||
          UnconfirmedPaymentState():
        return;
      case ReadyPaymentState() || InvoicePaymentState():
        this.store.dispatch(const DismissPaymentIntent());
      default:
    }
    this.payment = (place: place, intent: intent);
    if (place == Place.retry) this.tried = false;
    this.pay(intent);
  }

  /// Asks for `intent`, whose page on Stripe, if it has one, opens once it
  /// comes.
  void pay(Intent intent) {
    final credits = this._credits;
    if (credits != null && opensStripe(intent, credits)) this._stripe = true;
    this.store.dispatch(intent);
    this.notifyListeners();
  }

  /// Asks for the payment shown in `place` again, as it was asked.
  void payAgain(String place) {
    if (this.payment case (
      place: final last,
      :final intent,
    ) when last == place) {
      this.startPayment(place, intent);
    }
  }

  /// "Cancel" or "Close": the payment shown goes, unless the core keeps it.
  void dismissPayment() {
    this._stripe = false;
    this.store.dispatch(const DismissPaymentIntent());
  }

  /// Connects a wallet from `place`, again in place of wallet `replaces`.
  void connectWallet(String place, ConnectHow how, {int? replaces}) {
    this.flow = place;
    this.store.dispatch(ConnectWalletIntent(how: how, replaces: replaces));
    this.notifyListeners();
  }

  /// Asks for a string that connects `wallet` again, in its row, or for
  /// none.
  void paste(int? wallet) {
    this.pasting = wallet;
    this.notifyListeners();
  }

  /// "Cancel" or "Close": the flow ends.
  void dismissFlow() => this.store.dispatch(const DismissConnectIntent());

  /// Closes `place`'s chooser, ending what shows in it: its payment, which
  /// the core may keep, and its flow.
  void close(String place) {
    final credits = this._credits;
    this.open.remove(place);
    if (place == Place.extra) this.dollars = null;
    if (credits != null) {
      if (this.paymentPlace(credits) == place) this.dismissPayment();
      if (this.flowPlace(credits) == place) this.dismissFlow();
    }
    this.notifyListeners();
  }

  /// Makes `by` the plan's method, which says so once it holds.
  void setPlanMethod(PayWith by) {
    this._changing = (by: by, seen: false);
    this.store.dispatch(SetPlanMethodIntent(by: by));
  }

  /// Follows the credit as the core changes it.
  void _follow() {
    final credits = this._credits;
    if (credits == null) return;
    this._openStripe(credits);
    this._followPayment(credits);
    this._followChange(credits);
    this._followFlow(credits);
    this.notifyListeners();
  }

  /// Opens Stripe's page a tap asked for in the system browser, once its
  /// URL comes.
  void _openStripe(CreditsView credits) {
    if (!this._stripe) return;
    if (stripeUrl(credits) case final url?) {
      this._stripe = false;
      unawaited(openLink(url));
    }
  }

  /// Says a payment paid, which goes with its chooser; and puts a "Retry
  /// now" that failed in the plan's card.
  void _followPayment(CreditsView credits) {
    final payment = credits.payment;
    if (payment == null || !this._ending(payment)) {
      this._ended = false;
      return;
    }
    // The core shows it until it reads the dismissal.
    if (this._ended) return;
    this._ended = true;
    this._stripe = false;
    if (payment.state is PaidPaymentState) {
      this._said.add(paidWords(payment));
      final place = this._placeOfPayment(payment);
      this.open.remove(place);
      if (place == Place.extra) this.dollars = null;
    } else {
      this.tried = true;
    }
    this.store.dispatch(const DismissPaymentIntent());
  }

  /// Says the plan's method changed, once it holds.
  void _followChange(CreditsView credits) {
    final changing = this._changing;
    if (changing == null) return;
    if (credits.changing is PlanMethodCreditsChange) {
      this._changing = (by: changing.by, seen: true);
      return;
    }
    if (!changing.seen) return;
    // It ended: it held if the plan's method is the one asked for; if not,
    // the core said why, and the chooser stays.
    final plan = credits.methods.plan;
    final held = plan != null && keyOf(plan) == keyOf(changing.by);
    this._changing = null;
    if (!held) return;
    this._said.add("Payment method changed");
    this.open.remove(Place.plan);
  }

  /// Picks a wallet connected from a chooser, and ends its flow, as what
  /// asked for its string does.
  void _followFlow(CreditsView credits) {
    final connect = credits.connect;
    if (connect?.state is! ConnectedConnectState) {
      this._connected = false;
      return;
    }
    if (this._connected) return;
    this._connected = true;
    this.pasting = null;
    // Connected from a chooser, the wallet is picked in it; from "Add", the
    // chooser has done its work.
    final place = this._placeOfFlow(connect!);
    if (connect.wallet case final id?
        when place == Place.plan || place == Place.extra) {
      this.picks[place] = "wallet:$id";
    }
    if (place == Place.add) this.open.remove(Place.add);
    this.store.dispatch(const DismissConnectIntent());
  }
}
