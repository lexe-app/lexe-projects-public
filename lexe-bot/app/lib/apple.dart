// Selling through Apple, in the iOS app: StoreKit's prices of the products
// that lexe.bot's offer names and the months free of the plan's offer, each
// purchase from its tap until lexe.bot has added it, and every transaction
// Apple hands over, sent to lexe.bot and finished at Apple once lexe.bot's
// answer for it is final.
//
// Until then a transaction stays unfinished, so StoreKit itself keeps it,
// and hands it over again at the next start. The app also sends those
// unfinished on each return to it and before each purchase, as StoreKit
// refuses a product whose last purchase is unfinished.

import 'dart:async' show StreamSubscription, unawaited;

import 'package:app_rs_dart/ffi/app_rs.dart' show FailedCallException;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AppleOfferView,
        AppleOutcome,
        LockedSessionView,
        ReadySessionView,
        RecoveryCodeSessionView,
        SignedOutSessionView;
import 'package:flutter/widgets.dart' show AppLifecycleListener, ChangeNotifier;
import 'package:in_app_purchase_storekit/store_kit_2_wrappers.dart' as sk2;
import 'package:lexe_bot/app_store.dart'
    show AppStore, AppStoreError, AppleProduct, AppleTransaction, Bought;
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/markdown.dart' show openLink;

/// The purchases through Apple of `store`'s account, where the app sells
/// through Apple.
ApplePurchases? applePurchasesOf(ClientStore store) => _apple[store];

final Expando<ApplePurchases> _apple = Expando();

/// Apple's page of an Apple account's subscriptions, where every client but
/// the iOS app sends the user to cancel or renew the plan.
const appleSubscriptions = "https://apps.apple.com/account/subscriptions";

/// Opens Apple's subscriptions, to cancel or renew the plan there: Apple's
/// sheet where the app sells through Apple, else Apple's page.
Future<void> manageAtApple(ClientStore store) =>
    applePurchasesOf(store)?.manage() ?? openLink(appleSubscriptions);

/// The plan as Apple sells it: StoreKit's price, null until it says, and
/// the months free that its introductory offer gives this Apple account.
typedef ApplePlan = ({String? price, int freeMonths});

/// The months free that `intro`, the introductory offer of a subscription
/// at `price`, gives as lexe.bot credits them: paid up front at `price`,
/// for 2 to 12 whole months or a year, of which the first is paid for. 0
/// for any other offer.
int introFreeMonths(sk2.SK2SubscriptionOffer intro, double price) {
  if (intro.paymentMode != sk2.SK2SubscriptionOfferPaymentMode.payUpFront ||
      intro.periodCount != 1 ||
      intro.price != price) {
    return 0;
  }
  final months = switch (intro.period) {
    sk2.SK2SubscriptionPeriod(
      unit: sk2.SK2SubscriptionPeriodUnit.month,
      :final value,
    ) =>
      value,
    sk2.SK2SubscriptionPeriod(
      unit: sk2.SK2SubscriptionPeriodUnit.year,
      value: 1,
    ) =>
      12,
    _ => 0,
  };
  return months >= 2 && months <= 12 ? months - 1 : 0;
}

/// A purchase started by a tap here, of one product: under way, or how it
/// ended.
sealed class Purchase {
  const Purchase();
}

/// Apple's sheet is open.
final class Buying extends Purchase {
  const Buying();
}

/// Waiting for approval, as from a parent or a bank.
final class Waiting extends Purchase {
  const Waiting();
}

/// Bought at Apple, on its way to lexe.bot.
final class Adding extends Purchase {
  const Adding();
}

/// lexe.bot answered for it with `outcome`.
final class Answered extends Purchase {
  const Answered(this.outcome);

  final AppleOutcome outcome;
}

/// Bought at Apple, but lexe.bot couldn't be reached, so it stays
/// unfinished there until lexe.bot can be.
final class Unsent extends Purchase {
  const Unsent();
}

/// The App Store couldn't sell it.
final class Unsold extends Purchase {
  const Unsold(this.error);

  final AppStoreError error;
}

/// What Restore purchases found: the outcome of the Apple account's plan, if
/// it has one; or that lexe.bot or the App Store couldn't be reached.
sealed class Restored {
  const Restored();
}

/// The Apple account has no plan.
final class NoneRestored extends Restored {
  const NoneRestored();
}

/// lexe.bot answered for the Apple account's plan with `outcome`.
final class PlanRestored extends Restored {
  const PlanRestored(this.outcome);

  final AppleOutcome outcome;
}

/// lexe.bot or the App Store couldn't be reached.
final class Unrestored extends Restored {
  const Unrestored();
}

/// The purchases through Apple of one store's account, which the store
/// closes. A transaction that comes while no account is unlocked waits at
/// Apple until one is.
class ApplePurchases extends ChangeNotifier {
  /// Sells through `appStore` for `store`'s account.
  ApplePurchases(this.store, this.appStore) {
    _apple[this.store] = this;
    this.store.closeWith(this.close);
    this._transactions = this.appStore.transactions.listen(
      (transaction) => unawaited(this._send([transaction])),
    );
    this._lifecycle = AppLifecycleListener(onResume: this._resumed);
    this.store.session.addListener(this._follow);
    this.store.credits.addListener(this._follow);
    this._follow();
  }

  final ClientStore store;
  final AppStore appStore;

  /// Whether this Apple account may buy; null until asked.
  bool? canBuy;

  /// Each product StoreKit sells, by id; null until read, or if it couldn't
  /// be.
  Map<String, AppleProduct>? products;

  /// The months free that the plan's introductory offer gives this Apple
  /// account ([introFreeMonths]): 0 until StoreKit says, or without an
  /// offer that it may take.
  int planFreeMonths = 0;

  /// StoreKit couldn't be read.
  bool failed = false;

  /// The Apple account pays for a plan that isn't this lexe.bot account's,
  /// so it can't subscribe again.
  bool otherAccount = false;

  /// Each purchase started here, by its product.
  final Map<String, Purchase> purchases = {};

  /// What Restore purchases found last; null before, or while it runs.
  Restored? restored;

  /// Restore purchases runs.
  bool restoring = false;

  late final StreamSubscription<AppleTransaction> _transactions;
  late final AppLifecycleListener _lifecycle;

  /// The transactions on their way to lexe.bot, by id, which aren't sent
  /// again until lexe.bot answers.
  final Set<int> _sending = {};

  /// The account whose purchases these are.
  String? _account;

  /// Whether the account was unlocked, with what Apple sells for it known.
  bool _ready = false;

  /// What Apple sells for the account, while it is unlocked.
  AppleOfferView? get offer => switch (this.store.session.value) {
    ReadySessionView() => this.store.credits.value?.offer.apple,
    _ => null,
  };

  /// The price of `product`, once StoreKit said it.
  String? price(String product) => this.products?[product]?.price;

  /// The plan as Apple sells it.
  ApplePlan get plan => (
    price: switch (this.offer) {
      final offer? => this.price(offer.planProduct),
      null => null,
    },
    freeMonths: this.planFreeMonths,
  );

  /// Buys `product` for the account, once those unfinished are sent, whose
  /// answers its line then doesn't say.
  Future<void> buy(String product) async {
    final offer = this.offer;
    if (offer == null || this.busy(product)) return;
    this._set(product, const Buying());
    await this.flush(says: false);

    final Bought bought;
    try {
      bought = await this.appStore.buy(product, offer.accountToken);
    } on AppStoreError catch (e) {
      logger.warn("The App Store couldn't sell $product: ${e.why}");
      return this._set(product, Unsold(e));
    }
    switch (bought) {
      // Its transaction may have come first, and been answered for.
      case Bought.purchased when this.purchases[product] is Buying:
        this._set(product, const Adding());
      case Bought.purchased:
        break;
      case Bought.pending:
        this._set(product, const Waiting());
      case Bought.cancelled:
        this._set(product, null);
    }
  }

  /// Whether a purchase of `product` is under way.
  bool busy(String product) =>
      this.purchases[product] is Buying || this.purchases[product] is Adding;

  /// Sends lexe.bot each transaction unfinished at Apple, and has each
  /// purchase's line say its answer if `says`.
  Future<void> flush({bool says = true}) async {
    if (this.offer == null) return;
    final List<AppleTransaction> unfinished;
    try {
      unfinished = await this.appStore.unfinished();
    } catch (e) {
      return logger.warn("Couldn't read the unfinished purchases: $e");
    }
    await this._send(unfinished, says: says);
  }

  /// Reads what Apple sells, at what price, the months free of the plan's
  /// offer, and whether the Apple account pays for another lexe.bot
  /// account's plan.
  Future<void> load() async {
    final offer = this.offer;
    if (offer == null) return;
    this.failed = false;
    this.notifyListeners();
    try {
      this.canBuy = await this.appStore.available();
      this.products = await this.appStore.products([
        offer.planProduct,
        for (final pack in offer.packs) pack.product,
      ]);
      this.planFreeMonths = await this._freeMonths(offer.planProduct);
      await this._checkOthers(offer);
    } catch (e) {
      logger.warn("Couldn't read the App Store: $e");
      this.failed = true;
    }
    this.notifyListeners();
  }

  /// Asks the App Store for the Apple account's plan, which may ask for its
  /// password, and sends it to lexe.bot, which links it to this account if
  /// it is free to.
  Future<void> restore() async {
    final offer = this.offer;
    if (offer == null || this.restoring) return;
    this.restoring = true;
    this.restored = null;
    this.notifyListeners();

    Restored restored = const Unrestored();
    try {
      await this.appStore.sync();
      final plans = [
        for (final transaction in await this.appStore.entitlements())
          if (transaction.product == offer.planProduct) transaction,
      ];
      final outcomes = await this._send(plans);
      restored = switch (outcomes?.values.firstOrNull) {
        _ when plans.isEmpty => const NoneRestored(),
        final outcome? => PlanRestored(outcome),
        null => const Unrestored(),
      };
      await this._checkOthers(offer);
    } catch (e) {
      logger.warn("Couldn't restore the purchases: $e");
    }
    this.restoring = false;
    this.restored = restored;
    this.notifyListeners();
  }

  /// Opens Apple's sheet of the Apple account's subscriptions, or else its
  /// page.
  Future<void> manage() async {
    try {
      await this.appStore.manage();
    } catch (e) {
      logger.warn("Couldn't open Apple's subscriptions: $e");
      await openLink(appleSubscriptions);
    }
  }

  /// Stops following the App Store and the store.
  void close() {
    _apple[this.store] = null;
    this._transactions.cancel().ignore();
    this._lifecycle.dispose();
    this.store.session.removeListener(this._follow);
    this.store.credits.removeListener(this._follow);
    this.dispose();
  }

  void _resumed() => unawaited(this.flush());

  /// The months free that `plan`'s introductory offer gives this Apple
  /// account, once StoreKit says it may take the offer; else 0.
  Future<int> _freeMonths(String plan) async {
    final product = this.products?[plan];
    final intro = product?.intro;
    if (product == null || intro == null) return 0;
    final free = introFreeMonths(intro, product.amount);
    if (free == 0) return 0;
    try {
      return await this.appStore.introEligible(plan) ? free : 0;
    } catch (e) {
      logger.warn("Couldn't ask the App Store about $plan's offer: $e");
      return 0;
    }
  }

  /// Whether the Apple account pays for a plan that names another lexe.bot
  /// account, or none. Apple writes a token in capitals.
  Future<void> _checkOthers(AppleOfferView offer) async {
    final ours = offer.accountToken.toLowerCase();
    this.otherAccount = (await this.appStore.entitlements()).any(
      (transaction) =>
          transaction.product == offer.planProduct &&
          transaction.token?.toLowerCase() != ours,
    );
  }

  /// Once an account is unlocked with what Apple sells known, reads the App
  /// Store and sends what is unfinished; forgets this account's purchases
  /// once it is gone from the device.
  void _follow() {
    final session = this.store.session.value;
    final kept = this._account;
    this._account = switch (session) {
      SignedOutSessionView() => null,
      ReadySessionView(:final account) => account.number,
      LockedSessionView(:final account) ||
      RecoveryCodeSessionView(:final account) => account,
      _ => kept,
    };
    if (this._account != kept) {
      this.purchases.clear();
      this.restored = null;
      this.otherAccount = false;
    }

    final ready = this.offer != null;
    if (ready && !this._ready) {
      unawaited(this.load());
      unawaited(this.flush());
    }
    this._ready = ready;
  }

  /// Sends `transactions` to lexe.bot, but those on their way already, and
  /// finishes at Apple each whose answer is final ([_isFinal]). Gives each
  /// one's outcome by its id; null if lexe.bot couldn't be reached, when
  /// they stay unfinished for StoreKit to hand over again. Each purchase's
  /// line says how its product's transaction ended, if `says`.
  Future<Map<int, AppleOutcome>?> _send(
    List<AppleTransaction> transactions, {
    bool says = true,
  }) async {
    final offer = this.offer;
    if (offer == null) return null;
    final sent = [
      for (final transaction in transactions)
        if (this._sending.add(transaction.id)) transaction,
    ];
    if (sent.isEmpty) return {};

    final List<AppleOutcome> outcomes;
    try {
      outcomes = await this.store.appleTransactions([
        for (final transaction in sent) transaction.jws,
      ]);
    } on FailedCallException catch (e) {
      logger.warn("Couldn't send Apple's purchases: ${e.error.message}");
      if (says) {
        for (final transaction in sent) {
          this._answer(transaction.product, const Unsent());
        }
      }
      return null;
    } finally {
      this._sending.removeAll([for (final transaction in sent) transaction.id]);
    }

    final answered = <int, AppleOutcome>{};
    for (final (i, transaction) in sent.indexed) {
      final outcome = outcomes[i];
      answered[transaction.id] = outcome;
      if (says) this._answer(transaction.product, Answered(outcome));
      if (!_isFinal(outcome)) continue;
      try {
        await this.appStore.finish(transaction.id);
      } catch (e) {
        // It comes again, and lexe.bot answers that it has it.
        logger.warn("Couldn't finish transaction ${transaction.id}: $e");
      }
    }

    // An Apple account takes the plan's offer once, so ask again after any
    // transaction of the plan.
    if (sent.any((transaction) => transaction.product == offer.planProduct)) {
      this.planFreeMonths = await this._freeMonths(offer.planProduct);
      this.notifyListeners();
    }
    return answered;
  }

  /// Ends a purchase of `product` started here, if one is under way, wasn't
  /// sent, or had an answer that wasn't final: says how it ended, but for an
  /// approval, which the panel shows.
  void _answer(String product, Purchase ended) {
    switch (this.purchases[product]) {
      case Buying() || Adding() || Unsent():
        this._set(product, ended);
      case Answered(:final outcome) when !_isFinal(outcome):
        this._set(product, ended);
      case Waiting():
        this._set(product, null);
      default:
        break;
    }
  }

  void _set(String product, Purchase? purchase) {
    if (purchase == null) {
      this.purchases.remove(product);
    } else {
      this.purchases[product] = purchase;
    }
    this.notifyListeners();
  }
}

/// Whether lexe.bot's `outcome` for a transaction is final, so that the
/// transaction is finished at Apple. One lexe.bot can't add yet, or one
/// this version doesn't know, which may ask for it again, stays unfinished,
/// to be sent again.
bool _isFinal(AppleOutcome outcome) => switch (outcome) {
  AppleOutcome.credited ||
  AppleOutcome.already ||
  AppleOutcome.otherAccount ||
  AppleOutcome.sandbox ||
  AppleOutcome.refused => true,
  AppleOutcome.unread || AppleOutcome.unknown => false,
};
