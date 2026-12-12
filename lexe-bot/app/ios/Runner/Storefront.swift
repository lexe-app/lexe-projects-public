import Flutter
import StoreKit

/// The App Store's storefront, which Dart reads over the channel
/// `lexe.bot/storefront` to learn whether the app may link to the web to
/// pay, as only the United States' store allows.
///
/// Dart's method:
/// - `country`: the storefront's country, by StoreKit's three letters
///   (`USA`), or `nil` while StoreKit has none, as with no account signed in
///   to the App Store.
final class StorefrontChannel {
  private let channel: FlutterMethodChannel

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(
      name: "lexe.bot/storefront", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      guard call.method == "country" else {
        result(FlutterMethodNotImplemented)
        return
      }
      // Flutter takes its answer on the main thread.
      Task { @MainActor in
        let country = await Storefront.current?.countryCode
        result(country)
      }
    }
  }
}
