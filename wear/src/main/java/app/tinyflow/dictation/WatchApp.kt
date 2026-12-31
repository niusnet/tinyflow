package app.tinyflow.dictation

import android.app.Application
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Handler
import android.os.Looper
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import java.io.File
import java.io.IOException
import kotlin.concurrent.thread
import kotlin.math.roundToInt

val INK = Color.rgb(41, 24, 18)
val MUTED = Color.rgb(200, 200, 205)

fun Context.dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

fun surface(color: Int, radius: Float) = RippleDrawable(
    ColorStateList.valueOf(0x40ffffff),
    GradientDrawable().apply {
        cornerRadius = radius
        setColor(color)
    },
    null,
)

fun View.onTap(action: () -> Unit) = setOnClickListener {
    it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
    action()
}

/** The process hosts the app and the keyboard. Either one can start it. */
class WatchApp : Application() {
    /** Null while the models are being installed, then an error or an empty string. */
    var modelState: String? = null
        private set
    val onModel = mutableSetOf<() -> Unit>()

    /** The engine reads the models from files, so the first start unpacks them from the APK. */
    override fun onCreate() {
        super.onCreate()
        thread(name = "Higuaca models") {
            val result = try {
                install()
                ""
            } catch (_: IOException) {
                "Falta espacio para el modelo de voz"
            }
            Handler(Looper.getMainLooper()).post {
                modelState = result
                onModel.forEach { it() }
            }
        }
    }

    private fun install() {
        val dir = File(filesDir, "models").apply { mkdirs() }
        for (name in assets.list("models").orEmpty()) {
            val target = File(dir, name)
            val size = assets.openFd("models/$name").use { it.length }
            if (target.length() == size) continue
            val part = File(dir, "$name.part")
            assets.open("models/$name").use { input -> part.outputStream().use(input::copyTo) }
            if (!part.renameTo(target)) throw IOException(name)
        }
    }
}

/** Round button with the microphone, or the live wave while recording. */
class DictateButton(context: Context) : FrameLayout(context) {
    private val icon = ImageView(context).apply {
        setImageResource(R.drawable.ic_mic)
        scaleType = ImageView.ScaleType.CENTER
    }
    val wave = Wave(context)

    init {
        addView(icon, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        addView(wave, LayoutParams(context.dp(56), context.dp(56), android.view.Gravity.CENTER))
    }

    fun show(recording: Boolean, enabled: Boolean) {
        isEnabled = enabled
        alpha = if (enabled) 1f else .4f
        icon.visibility = if (recording) INVISIBLE else VISIBLE
        wave.visibility = if (recording) VISIBLE else INVISIBLE
        background = surface(if (recording) Color.rgb(74, 42, 35) else CORAL, context.dp(48).toFloat())
        contentDescription = if (recording) "Finalizar" else "Dictar"
        if (!recording) wave.update(0f)
    }
}

/** Languages of the bundled model. The app and the keyboard share the choice. */
object Language {
    private val names = linkedMapOf("es" to "Español", "en" to "English", "pt" to "Português", "it" to "Italiano")

    private fun prefs(context: Context) = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    fun code(context: Context) = prefs(context).getString("language", null) ?: "es"
    fun name(context: Context) = names.getValue(code(context))
    fun next(context: Context) {
        val codes = names.keys.toList()
        prefs(context).edit().putString("language", codes[(codes.indexOf(code(context)) + 1) % codes.size]).apply()
    }
}

fun label(context: Context, size: Float, color: Int = Color.WHITE) = TextView(context).apply {
    textSize = size
    // Keyboards default to a thin condensed font.
    typeface = Typeface.DEFAULT
    setTextColor(color)
    gravity = android.view.Gravity.CENTER
}
