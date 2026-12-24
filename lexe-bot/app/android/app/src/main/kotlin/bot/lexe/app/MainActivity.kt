package bot.lexe.app

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.WindowInsets
import android.view.WindowInsetsAnimation
import androidx.annotation.RequiresApi
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    /** Hands the links that open the app to `lib/code_link.dart`. */
    private var codeLink: MethodChannel? = null

    /** The link that started the app, until Dart takes it. */
    private var startLink: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        // A recreated activity, or one started from Recents, has its old
        // intent again.
        val fromRecents =
            intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (savedInstanceState == null && !fromRecents) {
            startLink = linkOf(intent)
        }
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            rereadInsetsAfterKeyboard()
        }
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val messenger = flutterEngine.dartExecutor.binaryMessenger
        val channel = MethodChannel(messenger, "lexe.bot/code_link")
        channel.setMethodCallHandler { call, result ->
            if (call.method == "take") {
                result.success(startLink)
                startLink = null
            } else {
                result.notImplemented()
            }
        }
        codeLink = channel
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        linkOf(intent)?.let { codeLink?.invokeMethod("link", it) }
    }

    /** The link that `intent` opens, if it opens one. */
    private fun linkOf(intent: Intent): String? =
        if (intent.action == Intent.ACTION_VIEW) intent.dataString else null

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
