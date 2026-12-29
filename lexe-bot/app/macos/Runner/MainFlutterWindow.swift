import Cocoa
import FlutterMacOS

class MainFlutterWindow: NSWindow, NSWindowDelegate {
  #if !MAC_APP_STORE
    private var updater: Updater?
  #endif

  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    let windowFrame = self.frame
    self.contentViewController = flutterViewController
    self.setFrame(windowFrame, display: true)

    // The app draws under a transparent title bar, as macOS apps with a
    // sidebar do; it leaves the bar's height free of controls.
    self.titlebarAppearsTransparent = true
    self.titleVisibility = .hidden
    self.styleMask.insert(.fullSizeContentView)
    self.minSize = NSSize(width: 420, height: 520)

    RegisterGeneratedPlugins(registry: flutterViewController)
    #if !MAC_APP_STORE
      self.updater = Updater(messenger: flutterViewController.engine.binaryMessenger)
    #endif

    // The window is its own delegate, for `windowShouldClose` below.
    self.delegate = self

    // Dart asks for the window (`lib/quit.dart`) when a question of its own
    // holds a quit, which may come while the app is hidden or behind another.
    FlutterMethodChannel(
      name: "lexe.bot/window", binaryMessenger: flutterViewController.engine.binaryMessenger
    ).setMethodCallHandler { [weak self] call, result in
      guard call.method == "show" else { return result(FlutterMethodNotImplemented) }
      // The Dock's icon bounces until the app is in front, for where macOS
      // leaves another app there.
      if !NSApp.isActive { NSApp.requestUserAttention(.criticalRequest) }
      NSApp.unhide(nil)
      NSApp.activate(ignoringOtherApps: true)
      if self?.isMiniaturized == true { self?.deminiaturize(nil) }
      self?.makeKeyAndOrderFront(nil)
      result(nil)
    }

    super.awakeFromNib()
  }

  /// The close button asks the app to quit, and leaves the window up. Closing
  /// this window, the app's last, would quit the app too, but Flutter asks
  /// Dart about a quit only once the window has gone, and Dart may hold the
  /// quit with a question that needs the window.
  func windowShouldClose(_ sender: NSWindow) -> Bool {
    NSApp.terminate(sender)
    return false
  }
}
