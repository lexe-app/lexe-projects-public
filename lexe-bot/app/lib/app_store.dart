// The App Store, which sells the plan and extra credits in the iOS app:
// StoreKit 2 through the Flutter team's plugin, or a fake that tests and the
// `design` flavor script.

import 'dart:async' show StreamController;

import 'package:flutter/services.dart' show PlatformException;
import 'package:in_app_purchase_platform_interface/in_app_purchase_platform_interface.dart'
    show InAppPurchasePlatform, PurchaseStatus;
import 'package:in_app_purchase_storekit/in_app_purchase_storekit.dart'
    show InAppPurchaseStoreKitPlatform, SK2PurchaseDetails;
import 'package:in_app_purchase_storekit/store_kit_2_wrappers.dart' as sk2;

/// A transaction that Apple signed: its id, which finishes it; its product;
/// the app account token it carries, if any; and its JWS, which lexe.bot's
/// server checks.
typedef AppleTransaction = ({
  int id,
  String product,
  String? token,
  String jws,
});

/// A product that StoreKit sells: its price in the storefront's currency,
/// `$29.99`, and as a number, `29.99`; and a subscription's introductory
/// offer, if it has one.
typedef AppleProduct = ({
  String price,
  double amount,
  sk2.SK2SubscriptionOffer? intro,
});

/// How Apple's sheet ended a purchase. A purchase's transaction comes
/// through [AppStore.transactions].
enum Bought { purchased, pending, cancelled }

/// Why the App Store couldn't sell, in StoreKit's words if it gave any.
class AppStoreError implements Exception {
  const AppStoreError(this.why, {this.unfinished = false});

  final String? why;

  /// An earlier purchase of the product is unfinished, so StoreKit refused
  /// another.
  final bool unfinished;
}

/// The App Store, as the app sells through it.
abstract interface class AppStore {
  /// Whether this Apple account may buy, which Screen Time can forbid.
  Future<bool> available();

  /// Each of `products` that StoreKit sells, by id.
  Future<Map<String, AppleProduct>> products(List<String> products);

  /// Whether this Apple account may take the introductory offer of
  /// subscription `product`. Throws if StoreKit can't say.
  Future<bool> introEligible(String product);

  /// Opens Apple's sheet to buy `product` for the lexe.bot account of
  /// `token`. Throws an [AppStoreError] if the App Store couldn't sell.
  Future<Bought> buy(String product, String token);

  /// Each transaction as it comes: a purchase that [buy] made, a renewal, an
  /// Ask to Buy approved, a purchase on another device, and, as the stream is
  /// first listened to, each one unfinished.
  Stream<AppleTransaction> get transactions;

  /// The transactions not yet finished.
  Future<List<AppleTransaction>> unfinished();

  /// The Apple account's subscriptions in force, a transaction each.
  Future<List<AppleTransaction>> entitlements();

  /// Brings the transactions up to date with the App Store, which may ask
  /// for the Apple account's password.
  Future<void> sync();

  /// Finishes transaction `id`, which the App Store then stops handing over.
  Future<void> finish(int id);

  /// Opens Apple's sheet of the Apple account's subscriptions.
  Future<void> manage();
}

/// The App Store through StoreKit 2.
class StoreKitAppStore implements AppStore {
  StoreKitAppStore() {
    InAppPurchaseStoreKitPlatform.registerPlatform();
  }

  @override
  Future<bool> available() => sk2.AppStore().canMakePayments();

  @override
  Future<Map<String, AppleProduct>> products(List<String> products) async => {
    for (final product in await sk2.SK2Product.products(products))
      product.id: (
        price: product.displayPrice,
        amount: product.price,
        // The plugin lists the introductory offer among the promotional ones.
        intro: product.subscription?.promotionalOffers
            .where(
              (offer) =>
                  offer.type == sk2.SK2SubscriptionOfferType.introductory,
            )
            .firstOrNull,
      ),
  };

  @override
  Future<bool> introEligible(String product) =>
      sk2.SK2Product.isIntroductoryOfferEligible(product);

  @override
  Future<Bought> buy(String product, String token) async {
    final sk2.SK2ProductPurchaseResult result;
    try {
      result = await sk2.SK2Product.purchase(
        product,
        options: sk2.SK2ProductPurchaseOptions(
          appAccountToken: token,
          quantity: 1,
        ),
      );
    } on PlatformException catch (e) {
      throw AppStoreError(
        e.message,
        unfinished: e.code == "storekit_duplicate_product_object",
      );
    }
    return switch (result) {
      // StoreKit hands over an unverified purchase too, for lexe.bot's server
      // to refuse.
      sk2.SK2ProductPurchaseResult.success ||
      sk2.SK2ProductPurchaseResult.unverified => Bought.purchased,
      sk2.SK2ProductPurchaseResult.pending => Bought.pending,
      sk2.SK2ProductPurchaseResult.userCancelled => Bought.cancelled,
    };
  }

  /// The plugin's stream, which listens to StoreKit's `Transaction.updates`
  /// while it has a listener, and which also says that a purchase is pending
  /// or cancelled, with no transaction.
  @override
  Stream<AppleTransaction> get transactions =>
      InAppPurchasePlatform.instance.purchaseStream.expand(
        (purchases) => [
          for (final purchase in purchases)
            if (purchase case SK2PurchaseDetails(
              status: PurchaseStatus.purchased || PurchaseStatus.restored,
              sk2Transaction: final transaction?,
            ))
              ?_transaction(transaction),
        ],
      );

  @override
  Future<List<AppleTransaction>> unfinished() async => [
    for (final transaction in await sk2.SK2Transaction.unfinishedTransactions())
      ?_transaction(transaction),
  ];

  @override
  Future<List<AppleTransaction>> entitlements() async => [
    for (final transaction in await sk2.SK2Transaction.currentEntitlements())
      ?_transaction(transaction),
  ];

  @override
  Future<void> sync() => sk2.AppStore().sync();

  @override
  Future<void> finish(int id) => sk2.SK2Transaction.finish(id);

  @override
  Future<void> manage() => sk2.AppStore().showManageSubscriptions();

  /// Ours of `transaction`, if it has an id and a JWS, as every verified
  /// one has.
  static AppleTransaction? _transaction(sk2.SK2Transaction transaction) {
    final id = int.tryParse(transaction.id);
    final jws = transaction.receiptData;
    if (id == null || id == 0 || jws == null || jws.isEmpty) return null;
    return (
      id: id,
      product: transaction.productId,
      token: transaction.appAccountToken,
      jws: jws,
    );
  }
}

/// How the fake ends each purchase: as Apple's sheet ends it, or failing.
enum FakeBuy { purchased, pending, cancelled, failed, unfinished }

/// An App Store that tests and the `design` flavor script: its prices, the
/// plan's introductory offer, how each purchase ends, and the Apple
/// account's transactions, which it signs as the core's fake reads them,
/// `fake-jws:` and their JSON. It records what the app asked of it.
class FakeAppStore implements AppStore {
  FakeAppStore({
    this.canBuy = true,
    this.answers = true,
    this.ends = FakeBuy.purchased,
    this.sandbox = false,
    this.intro,
    this.eligible = true,
  });

  /// The App Store's US prices of the core fake's products, in dollars.
  static const usPrices = {
    "bot.lexe.plan.monthly": 29.99,
    "bot.lexe.credit.10k": 11.99,
    "bot.lexe.credit.25k": 29.99,
    "bot.lexe.credit.50k": 59.99,
    "bot.lexe.credit.100k": 119.99,
  };

  /// An introductory offer paid up front: `months` whole months, or a year
  /// for 12, for `price`.
  static sk2.SK2SubscriptionOffer upFront(int months, double price) =>
      sk2.SK2SubscriptionOffer(
        price: price,
        type: sk2.SK2SubscriptionOfferType.introductory,
        period: months == 12
            ? const sk2.SK2SubscriptionPeriod(
                value: 1,
                unit: sk2.SK2SubscriptionPeriodUnit.year,
              )
            : sk2.SK2SubscriptionPeriod(
                value: months,
                unit: sk2.SK2SubscriptionPeriodUnit.month,
              ),
        periodCount: 1,
        paymentMode: sk2.SK2SubscriptionOfferPaymentMode.payUpFront,
      );

  /// The plan's introductory offer, if it has one.
  sk2.SK2SubscriptionOffer? intro;

  /// Whether this Apple account may take [intro]; null where StoreKit
  /// can't say.
  bool? eligible;

  /// Whether this Apple account may buy.
  bool canBuy;

  /// Whether it answers for prices.
  bool answers;

  /// How the next purchases end.
  FakeBuy ends;

  /// Whether it is the sandbox, whose transactions say so.
  bool sandbox;

  /// The transactions not yet finished, kept as a restart would keep them.
  final List<AppleTransaction> pending = [];

  /// The Apple account's subscriptions in force.
  final List<AppleTransaction> subscriptions = [];

  /// Each purchase asked for, with its token, in order.
  final List<({String product, String token})> bought = [];

  /// Each transaction finished, by id, in order.
  final List<int> finished = [];

  int syncs = 0;
  int manages = 0;

  /// The purchases waiting for approval, by product, which [approve] ends.
  final List<({String product, String token})> _asked = [];

  int _nextId = 2000000000;
  final StreamController<AppleTransaction> _transactions =
      StreamController.broadcast();

  /// A transaction of `product` for the account of `token`.
  AppleTransaction transaction(String product, String? token) {
    final id = this._nextId++;
    final sandbox = this.sandbox ? ',"sandbox":true' : "";
    final named = token == null ? "" : ',"token":"$token"';
    return (
      id: id,
      product: product,
      token: token,
      jws: 'fake-jws:{"id":"$id","product":"$product"$named$sandbox}',
    );
  }

  /// Hands `transaction` over as StoreKit does one that comes by itself, as
  /// a renewal, and keeps it until it is finished.
  void deliver(AppleTransaction transaction) {
    this.pending.add(transaction);
    this._transactions.add(transaction);
  }

  /// Approves each purchase that waits for approval.
  void approve() {
    for (final (:product, :token) in this._asked) {
      this.deliver(this.transaction(product, token));
    }
    this._asked.clear();
  }

  @override
  Future<bool> available() async => this.canBuy;

  @override
  Future<Map<String, AppleProduct>> products(List<String> products) async {
    if (!this.answers) throw const AppStoreError("No answer");
    return {
      for (final product in products)
        if (FakeAppStore.usPrices[product] case final amount?)
          product: (
            price: "\$${amount.toStringAsFixed(2)}",
            amount: amount,
            intro: product.contains(".plan.") ? this.intro : null,
          ),
    };
  }

  @override
  Future<bool> introEligible(String product) async =>
      this.eligible ?? (throw const AppStoreError("No answer"));

  @override
  Future<Bought> buy(String product, String token) async {
    this.bought.add((product: product, token: token));
    if (this.pending.any((t) => t.product == product)) {
      throw const AppStoreError(null, unfinished: true);
    }
    switch (this.ends) {
      case FakeBuy.purchased:
        final transaction = this.transaction(product, token);
        if (product.contains(".plan.")) this.subscriptions.add(transaction);
        this.deliver(transaction);
        return Bought.purchased;
      case FakeBuy.pending:
        this._asked.add((product: product, token: token));
        return Bought.pending;
      case FakeBuy.cancelled:
        return Bought.cancelled;
      case FakeBuy.failed:
        throw const AppStoreError("Cannot connect to iTunes Store");
      case FakeBuy.unfinished:
        throw const AppStoreError(null, unfinished: true);
    }
  }

  @override
  Stream<AppleTransaction> get transactions => this._transactions.stream;

  @override
  Future<List<AppleTransaction>> unfinished() async => [...this.pending];

  @override
  Future<List<AppleTransaction>> entitlements() async => [
    ...this.subscriptions,
  ];

  @override
  Future<void> sync() async => this.syncs++;

  @override
  Future<void> finish(int id) async {
    this.finished.add(id);
    this.pending.removeWhere((t) => t.id == id);
  }

  @override
  Future<void> manage() async => this.manages++;
}
