import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private var storefront: StorefrontChannel?

  /// Whether the app switcher's picture hides the screen, as Dart last said
  /// (`lib/app_switcher.dart`).
  private(set) var hidesInSwitcher = false

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    let messenger = engineBridge.applicationRegistrar.messenger()
    storefront = StorefrontChannel(messenger: messenger)
    FlutterMethodChannel(
      name: "lexe.bot/app_switcher", binaryMessenger: messenger
    ).setMethodCallHandler { [weak self] call, result in
      guard call.method == "hide", let hide = call.arguments as? Bool else {
        return result(FlutterMethodNotImplemented)
      }
      self?.hidesInSwitcher = hide
      result(nil)
    }
  }
}
