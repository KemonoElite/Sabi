// The only Kotlin in Sabi. Android's WebView, window insets, MediaStore
// and clipboard are JVM-only APIs, so these few calls live here and are
// driven from Rust (see ../../../src/lib.rs). All decisions are made in Rust.
package io.github.kemonoelite.sabi.bridge

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.CookieManager
import android.webkit.WebView
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.IOException
import java.util.Locale

@InvokeArg
class UserAgentArgs {
    var userAgent: String? = null
}

@InvokeArg
class SystemBarsArgs {
    var color: Int = Color.TRANSPARENT
    var light: Boolean = false
    var immersive: Boolean = false
}

@InvokeArg
class SaveArgs {
    lateinit var path: String
    lateinit var mime: String
    lateinit var name: String
}

@InvokeArg
class PathArgs {
    lateinit var path: String
}

/** Separate class so it can't clash with another FileProvider in the app. */
class SabiFileProvider : FileProvider()

@TauriPlugin
class SabiPlugin(private val activity: Activity) : Plugin(activity) {
    private var webView: WebView? = null
    private var bars = SystemBarsArgs()

    private val content: ViewGroup
        get() = activity.findViewById(android.R.id.content)

    override fun load(webView: WebView) {
        this.webView = webView

        CookieManager.getInstance().apply {
            setAcceptCookie(true)
            setAcceptThirdPartyCookies(webView, true)
        }
        webView.settings.apply {
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = false
            setSupportZoom(true)
            builtInZoomControls = true
            displayZoomControls = false
        }
        webView.overScrollMode = View.OVER_SCROLL_NEVER
        webView.isVerticalScrollBarEnabled = false
        webView.isHorizontalScrollBarEnabled = false
        webView.setLayerType(View.LAYER_TYPE_HARDWARE, null)

        // Draw edge to edge and keep the WebView clear of the status bar,
        // navigation bar and keyboard; the gap shows Facebook's theme colour.
        WindowCompat.setDecorFitsSystemWindows(activity.window, false)
        // Needed for keyboard insets before Android 11.
        @Suppress("DEPRECATION")
        activity.window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
            val sys = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
            if (bars.immersive) {
                v.setPadding(0, 0, 0, ime.bottom)
            } else {
                v.setPadding(sys.left, sys.top, sys.right, maxOf(sys.bottom, ime.bottom))
            }
            WindowInsetsCompat.CONSUMED
        }
        applyBars()
    }

    private fun applyBars() {
        val window = activity.window
        val controller = WindowInsetsControllerCompat(window, window.decorView)
        if (bars.immersive) {
            controller.hide(WindowInsetsCompat.Type.systemBars())
            controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        } else {
            controller.show(WindowInsetsCompat.Type.systemBars())
            controller.isAppearanceLightStatusBars = bars.light
            controller.isAppearanceLightNavigationBars = bars.light
        }
        content.setBackgroundColor(bars.color)
        ViewCompat.requestApplyInsets(content)
    }

    @Command
    fun deviceInfo(invoke: Invoke) {
        val config = activity.resources.configuration
        invoke.resolve(JSObject().apply {
            put("landscape", config.orientation == Configuration.ORIENTATION_LANDSCAPE)
            put("smallestWidthDp", config.smallestScreenWidthDp)
            put("locale", Locale.getDefault().toLanguageTag())
        })
    }

    @Command
    fun setUserAgent(invoke: Invoke) {
        val args = invoke.parseArgs(UserAgentArgs::class.java)
        activity.runOnUiThread {
            // null restores the WebView's default.
            webView?.settings?.userAgentString = args.userAgent
            invoke.resolve()
        }
    }

    @Command
    fun setSystemBars(invoke: Invoke) {
        val args = invoke.parseArgs(SystemBarsArgs::class.java)
        activity.runOnUiThread {
            bars = args
            applyBars()
            invoke.resolve()
        }
    }

    @Command
    fun saveToDownloads(invoke: Invoke) {
        val args = invoke.parseArgs(SaveArgs::class.java)
        // Videos can be large; copy off the UI thread.
        Thread {
            try {
                val src = File(args.path)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    val resolver = activity.contentResolver
                    val values = ContentValues().apply {
                        put(MediaStore.Downloads.DISPLAY_NAME, args.name)
                        put(MediaStore.Downloads.MIME_TYPE, args.mime)
                        put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
                        put(MediaStore.Downloads.IS_PENDING, 1)
                    }
                    val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                        ?: throw IOException("MediaStore refused the file")
                    try {
                        val out = resolver.openOutputStream(uri) ?: throw IOException("no output stream")
                        out.use { o -> src.inputStream().use { it.copyTo(o) } }
                        values.clear()
                        values.put(MediaStore.Downloads.IS_PENDING, 0)
                        resolver.update(uri, values, null, null)
                    } catch (e: Exception) {
                        resolver.delete(uri, null, null)
                        throw e
                    }
                } else {
                    @Suppress("DEPRECATION")
                    val dir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
                    dir.mkdirs()
                    src.copyTo(uniqueFile(dir, args.name))
                }
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject(e.message ?: "save failed")
            }
        }.start()
    }

    /** `dir/name`, or `name (1).ext` etc. if taken. MediaStore does this itself. */
    private fun uniqueFile(dir: File, name: String): File {
        var file = File(dir, name)
        val dot = name.lastIndexOf('.')
        val stem = if (dot > 0) name.substring(0, dot) else name
        val ext = if (dot > 0) name.substring(dot) else ""
        var n = 1
        while (file.exists()) {
            file = File(dir, "$stem ($n)$ext")
            n++
        }
        return file
    }

    @Command
    fun copyImage(invoke: Invoke) {
        val args = invoke.parseArgs(PathArgs::class.java)
        try {
            val dir = File(activity.cacheDir, "clipboard_images").apply { mkdirs() }
            var file = File(args.path)
            if (file.parentFile?.canonicalPath != dir.canonicalPath) {
                file = file.copyTo(File(dir, file.name), overwrite = true)
            }
            val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.sabi.fileprovider", file)
            val clipboard = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            clipboard.setPrimaryClip(ClipData.newUri(activity.contentResolver, "Image", uri))
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "copy failed")
        }
    }
}
