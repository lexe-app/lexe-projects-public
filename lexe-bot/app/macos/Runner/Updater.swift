#if !MAC_APP_STORE
import FlutterMacOS
import Sparkle

/// Sparkle's updater, which Dart drives over the channel `lexe.bot/updater`.
///
/// Sparkle checks at launch and each day, and downloads an update in the
/// background. It then holds the install for Dart, which runs it when the
/// user restarts; otherwise Sparkle installs the update when the app quits.
///
/// Only a build whose Info.plist names a feed and a key has an updater, as
/// CI's do. The Mac App Store's build (`MAC_APP_STORE`) leaves it out, with
/// Sparkle, as the store updates it.
///
/// Dart's methods:
/// - `state`: the state below, or `nil` without an updater.
/// - `check`: checks now, unless Sparkle is checking already or holds an
///   update.
/// - `install`: installs the update that Sparkle holds, and relaunches.
///
/// Each change of state is sent to Dart as `state`. A state is a map whose
/// `kind` is `idle`, `checking`, `downloading`, `upToDate`, `ready` with the
/// update's `version`, or `failed` with an `error`.
final class Updater: NSObject, SPUUpdaterDelegate {
  private let channel: FlutterMethodChannel
  private var updater: SPUUpdater?
  private var state = ["kind": "idle"]
  /// Sparkle's block that installs the update it holds, and relaunches.
  private var install: (() -> Void)?

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(
      name: "lexe.bot/updater", binaryMessenger: messenger)
    super.init()
    channel.setMethodCallHandler { [weak self] call, result in
      self?.handle(call, result)
    }

    // Xcode leaves a setting empty unless the build sets it.
    let configured = ["SUFeedURL", "SUPublicEDKey"].allSatisfy { key in
      let value = Bundle.main.object(forInfoDictionaryKey: key) as? String
      return !(value ?? "").isEmpty
    }
    guard configured else { return }

    let updater = SPUUpdater(
      hostBundle: .main,
      applicationBundle: .main,
      userDriver: SPUStandardUserDriver(hostBundle: .main, delegate: nil),
      delegate: self)
    do {
      try updater.start()
    } catch {
      NSLog("lexe.bot: Sparkle didn't start: \(error)")
      return
    }
    self.updater = updater
    // Sparkle starts its daily schedule a run loop cycle after `start`, from
    // its last check. A check now comes first, so the app checks at launch.
    updater.checkForUpdatesInBackground()
  }

  private func handle(_ call: FlutterMethodCall, _ result: FlutterResult) {
    switch call.method {
    case "state":
      result(updater == nil ? nil : state)
    case "check":
      if let updater, !updater.sessionInProgress {
        updater.checkForUpdatesInBackground()
      }
      result(nil)
    case "install":
      install?()
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private func set(_ state: [String: String]) {
    self.state = state
    channel.invokeMethod("state", arguments: state)
  }

  // MARK: SPUUpdaterDelegate

  func updater(_ updater: SPUUpdater, mayPerform updateCheck: SPUUpdateCheck)
    throws
  {
    set(["kind": "checking"])
  }

  func updater(_ updater: SPUUpdater, didFindValidUpdate item: SUAppcastItem) {
    set(["kind": "downloading"])
  }

  func updaterDidNotFindUpdate(_ updater: SPUUpdater, error: Error) {
    set(["kind": "upToDate"])
  }

  /// Holds the downloaded update for Dart to install, which stalls Sparkle's
  /// checks until the app quits.
  func updater(
    _ updater: SPUUpdater,
    willInstallUpdateOnQuit item: SUAppcastItem,
    immediateInstallationBlock: @escaping () -> Void
  ) -> Bool {
    install = immediateInstallationBlock
    set(["kind": "ready", "version": item.displayVersionString])
    return true
  }

  /// Sparkle ends a check that found no update with an error, after saying
  /// so above.
  func updater(
    _ updater: SPUUpdater,
    didFinishUpdateCycleFor updateCheck: SPUUpdateCheck,
    error: Error?
  ) {
    if state["kind"] == "upToDate" { return }
    if let error {
      set(["kind": "failed", "error": error.localizedDescription])
    } else {
      set(["kind": "idle"])
    }
  }
}
#endif
