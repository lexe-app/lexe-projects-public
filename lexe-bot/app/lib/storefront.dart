// The App Store's storefront, the country whose store the device's account
// buys from, as `ios/Runner/Storefront.swift` reads it from StoreKit.

import 'dart:async' show TimeoutException;

import 'package:flutter/services.dart'
    show MethodChannel, MissingPluginException, PlatformException;
import 'package:lexe_bot/cfg.dart' as cfg;
import 'package:lexe_bot/logger.dart' as logger;

const MethodChannel _channel = MethodChannel("lexe.bot/storefront");

/// How long StoreKit may take to answer.
const Duration _wait = Duration(seconds: 1);

/// Whether the App Store's storefront is the United States', the one store
/// where Apple lets an app link to the web to pay. Asks StoreKit each time,
/// as a device's account can move to another store. Any answer but `USA`,
/// an error, or none within a second counts as another store.
Future<bool> inUnitedStates() async => await _country() == "USA";

/// The storefront's country, by its three letters, or null.
Future<String?> _country() async {
  if (cfg.flavor == "design" && cfg.fakeStorefront.isNotEmpty) {
    return cfg.fakeStorefront;
  }
  try {
    return await _channel.invokeMethod<String>("country").timeout(_wait);
  } on PlatformException catch (e) {
    logger.warn("Couldn't read the storefront: ${e.message}");
  } on MissingPluginException {
    logger.warn("This build reads no storefront");
  } on TimeoutException {
    logger.warn("The storefront didn't answer in time");
  }
  return null;
}
