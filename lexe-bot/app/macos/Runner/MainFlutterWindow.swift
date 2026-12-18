import Cocoa
import FlutterMacOS

class MainFlutterWindow: NSWindow {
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

    super.awakeFromNib()
  }
}
