package bot.lexe.app

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.WindowInsets
import android.view.WindowInsetsAnimation
import android.view.WindowManager
import androidx.annotation.RequiresApi
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    companion object {
        /**
         * The process's one engine. Android can destroy the activity and keep
         * the process, as on Back or when the user turns on bold text, and
         * Rust, with the open client, runs on there. Were the engine
         * destroyed with the activity, Rust's next answer to a Dart call
         * still pending would abort the process.
         */
        private var engine: FlutterEngine? = null

        /**
         * Whether Dart handles Back, as with a page open. Dart says so only
         * when it changes, so a new activity takes it from here.
         */
        private var dartHandlesBack = false

        /**
         * Whether Recents hides the app's screen, as `lib/app_switcher.dart`
         * last said. A new activity takes it from here.
         */
        private var hidesInRecents = false

        /** Has `hide` take what `lib/app_switcher.dart` says from now on. */
        private fun onHide(engine: FlutterEngine, hide: (Boolean) -> Unit) {
            val messenger = engine.dartExecutor.binaryMessenger
            MethodChannel(messenger, "lexe.bot/app_switcher")
                .setMethodCallHandler { call, result ->
                    if (call.method == "hide") {
                        hide(call.arguments as Boolean)
                        result.success(null)
                    } else {
                        result.notImplemented()
                    }
                }
        }
    }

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
        // Flutter restores this only for an engine from its cache, and else
        // resets it.
        val handlesBack = dartHandlesBack
        super.onCreate(savedInstanceState)
        setFrameworkHandlesBack(handlesBack)
        hideInRecents(hidesInRecents)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            rereadInsetsAfterKeyboard()
        }
    }

    override fun setFrameworkHandlesBack(frameworkHandlesBack: Boolean) {
        super.setFrameworkHandlesBack(frameworkHandlesBack)
        dartHandlesBack = frameworkHandlesBack
    }

    // Flutter runs Dart in a provided engine once.
    override fun provideFlutterEngine(context: Context): FlutterEngine =
        engine ?: FlutterEngine(
            context.applicationContext,
            flutterShellArgs.toArray(),
        ).also { engine = it }

    // Else an intent, which any app can send, could have the engine destroyed.
    override fun shouldDestroyEngineWithHost(): Boolean = false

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
        onHide(flutterEngine, ::hideInRecents)
        // Dart takes only the link that started it.
        if (flutterEngine.dartExecutor.isExecutingDart) {
            startLink?.let { channel.invokeMethod("link", it) }
            startLink = null
        }
    }

    override fun cleanUpFlutterEngine(flutterEngine: FlutterEngine) {
        // Else the engine would keep this activity.
        codeLink?.setMethodCallHandler(null)
        codeLink = null
        // Dart runs on, and the last incognito chat may end meanwhile.
        onHide(flutterEngine) { hidesInRecents = it }
        super.cleanUpFlutterEngine(flutterEngine)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        linkOf(intent)?.let { codeLink?.invokeMethod("link", it) }
    }

    /**
     * Blanks the app's picture in Recents, or stops. Before Android 13 only a
     * secure window does, which blocks screenshots and recordings too.
     */
    private fun hideInRecents(hide: Boolean) {
        hidesInRecents = hide
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            setRecentsScreenshotEnabled(!hide)
        } else if (hide) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
        }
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
