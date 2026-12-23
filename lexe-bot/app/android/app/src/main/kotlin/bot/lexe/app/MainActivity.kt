package bot.lexe.app

import android.os.Build
import android.os.Bundle
import android.view.WindowInsets
import android.view.WindowInsetsAnimation
import androidx.annotation.RequiresApi
import io.flutter.embedding.android.FlutterActivity

class MainActivity : FlutterActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            rereadInsetsAfterKeyboard()
        }
    }

    /**
     * When the keyboard hides, Flutter's engine can report its old height
     * again, leaving an empty band at the bottom of the page. Ask Android
     * for the current insets after each keyboard animation.
     *
     * TODO(ai): Remove once Flutter's stable has flutter/flutter#191453
     */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun rereadInsetsAfterKeyboard() {
        val decorView = window.decorView
        val callback = object : WindowInsetsAnimation.Callback(
            WindowInsetsAnimation.Callback.DISPATCH_MODE_CONTINUE_ON_SUBTREE
        ) {
            override fun onProgress(
                insets: WindowInsets,
                runningAnimations: List<WindowInsetsAnimation>,
            ) = insets

            override fun onEnd(animation: WindowInsetsAnimation) {
                if (animation.typeMask and WindowInsets.Type.ime() == 0) return

                // FlutterView gets onEnd after the decor view. Post the
                // request so it runs after Flutter reapplies its insets.
                decorView.post {
                    decorView.requestApplyInsets()
                }
            }
        }
        decorView.setWindowInsetsAnimationCallback(callback)
    }
}
