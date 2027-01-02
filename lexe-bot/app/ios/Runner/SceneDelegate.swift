import Flutter
import UIKit

class SceneDelegate: FlutterSceneDelegate {
  /// Hides the screen from the picture that iOS takes for the app switcher
  /// once the app is in the background. Flutter may draw no frame before
  /// then, so the cover is UIKit's.
  private var cover: UIView?

  override func sceneWillResignActive(_ scene: UIScene) {
    super.sceneWillResignActive(scene)
    let app = UIApplication.shared.delegate as? AppDelegate
    guard app?.hidesInSwitcher == true, cover == nil, let window = window else { return }

    let cover = UIView(frame: window.bounds)
    cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    // `LxPalette`'s backgrounds.
    cover.backgroundColor = UIColor { traits in
      traits.userInterfaceStyle == .dark
        ? UIColor(red: 0x11 / 255, green: 0x14 / 255, blue: 0x15 / 255, alpha: 1)
        : UIColor(red: 0xf9 / 255, green: 0xfa / 255, blue: 0xfb / 255, alpha: 1)
    }
    window.addSubview(cover)
    self.cover = cover
  }

  override func sceneDidBecomeActive(_ scene: UIScene) {
    super.sceneDidBecomeActive(scene)
    cover?.removeFromSuperview()
    cover = nil
  }
}
