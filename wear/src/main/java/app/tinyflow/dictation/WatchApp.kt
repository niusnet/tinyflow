package app.tinyflow.dictation

import android.animation.ValueAnimator
import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.wear.tiles.TileService
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceUpdateRequester
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.UUID
import kotlin.concurrent.thread
import kotlin.math.roundToInt

// ─────────────────────── Higuaca Braun/Matte-Charcoal Watch Palette ───────────────────────

val BG_WATCH = Color.rgb(12, 12, 11)
val BG_SURFACE = Color.rgb(24, 24, 22)
val BG_ELEVATED = Color.rgb(34, 34, 31)
val LINE_SUBTLE = Color.argb(28, 239, 237, 231)
val INK_PRIMARY = Color.rgb(239, 237, 231)
val INK_SECONDARY = Color.rgb(154, 151, 143)
val INK_MUTED = Color.rgb(104, 102, 96)
val SIGNAL_REC = Color.rgb(224, 79, 51)
val SIGNAL_REC_SOFT = Color.rgb(56, 26, 20)
val SIGNAL_OK = Color.rgb(52, 168, 110)
val SIGNAL_PIN = Color.rgb(212, 146, 52)

// Kept for shared code compatibility
val INK = Color.rgb(41, 24, 18)
val MUTED = INK_SECONDARY

fun Context.dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

fun Context.roundHorizontalPad(): Int {
    val w = resources.displayMetrics.widthPixels
    return if (resources.configuration.isScreenRound) (w * 0.11f).roundToInt() else dp(12)
}

fun surface(color: Int, radius: Float, strokeColor: Int = 0, strokePx: Int = 0) = RippleDrawable(
    ColorStateList.valueOf(0x33efede7),
    GradientDrawable().apply {
        cornerRadius = radius
        setColor(color)
        if (strokeColor != 0 && strokePx > 0) setStroke(strokePx, strokeColor)
    },
    null,
)

fun View.onTap(action: () -> Unit) = setOnClickListener {
    it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
    action()
}

fun label(
    context: Context,
    size: Float,
    color: Int = INK_PRIMARY,
    bold: Boolean = false,
    mono: Boolean = false,
) = TextView(context).apply {
    textSize = size
    typeface = when {
        mono && bold -> Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
        mono -> Typeface.MONOSPACE
        bold -> Typeface.DEFAULT_BOLD
        else -> Typeface.DEFAULT
    }
    setTextColor(color)
    gravity = Gravity.CENTER
}

fun hairline(context: Context): View = View(context).apply {
    setBackgroundColor(LINE_SUBTLE)
    layoutParams = LinearLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        maxOf(1, context.dp(1)),
    )
}

fun formatDuration(sec: Int): String {
    val s = sec.coerceAtLeast(0)
    val m = s / 60
    val rem = s % 60
    return String.format(Locale.US, "%02d:%02d", m, rem)
}

fun formatRelative(epochMs: Long): String {
    val diffMin = ((System.currentTimeMillis() - epochMs) / 60_000L).coerceAtLeast(0L)
    if (diffMin < 1L) return "ahora"
    if (diffMin < 60L) return "hace ${diffMin}m"
    val diffHr = diffMin / 60L
    if (diffHr < 24L) return "hace ${diffHr}h"
    return SimpleDateFormat("d MMM · HH:mm", Locale.forLanguageTag("es")).format(Date(epochMs))
}

/** Requests a refresh of both the Wear OS Tile and Watch Face Complication. */
fun refreshWatchSurfaces(context: Context) {
    runCatching {
        TileService.getUpdater(context).requestUpdate(HiguacaTileService::class.java)
    }
    runCatching {
        ComplicationDataSourceUpdateRequester.create(
            context,
            ComponentName(context, HiguacaComplicationService::class.java),
        ).requestUpdateAll()
    }
}

// ─────────────────────── Application Lifecycle ───────────────────────

/** The process hosts the app, recording service, tile, complication, and keyboard. */
class WatchApp : Application() {
    /** Null while the models are being installed, then an error or an empty string. */
    var modelState: String? = null
        private set
    val onModel = mutableSetOf<() -> Unit>()

    override fun onCreate() {
        super.onCreate()
        thread(name = "Higuaca models") {
            val result = try {
                install()
                ""
            } catch (_: IOException) {
                "Falta espacio para el modelo"
            }
            Handler(Looper.getMainLooper()).post {
                modelState = result
                onModel.forEach { it() }
            }
        }
        // Best-effort retry of any offline notes waiting to sync to the phone.
        WatchSync.syncPending(this)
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

// ─────────────────────── Tactile Braun Studio Record Dial ───────────────────────

/** Circular record dial with concentric vermilion audio-level ring, mic glyph, and stop square. */
class WatchRecordDial(context: Context) : FrameLayout(context) {
    private val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        color = SIGNAL_REC
    }
    private val haloPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        color = Color.argb(72, 224, 79, 51)
    }
    private val discPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
    }
    private val stopPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        color = INK_PRIMARY
    }
    private val rect = RectF()

    private val icon = ImageView(context).apply {
        setImageResource(R.drawable.ic_mic)
        scaleType = ImageView.ScaleType.CENTER
    }

    private var recording = false
    private var level = 0f
    private val meter = ValueAnimator().apply {
        duration = 90
        addUpdateListener {
            level = it.animatedValue as Float
            invalidate()
        }
    }

    init {
        setWillNotDraw(false)
        addView(icon, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
    }

    fun updateLevel(peak: Float) {
        meter.cancel()
        meter.setFloatValues(level, peak.coerceIn(0f, 1f))
        meter.start()
    }

    fun show(isRecording: Boolean, enabled: Boolean) {
        recording = isRecording
        isEnabled = enabled
        alpha = if (enabled) 1f else 0.38f
        icon.visibility = if (isRecording) INVISIBLE else VISIBLE
        contentDescription = if (isRecording) "Detener dictado" else "Dictar"
        if (!isRecording) {
            meter.cancel()
            level = 0f
        }
        invalidate()
    }

    override fun onDetachedFromWindow() {
        meter.cancel()
        super.onDetachedFromWindow()
    }

    override fun onDraw(canvas: Canvas) {
        val cx = width / 2f
        val cy = height / 2f
        val maxR = minOf(cx, cy) - context.dp(2)
        val innerR = maxR * 0.78f

        if (recording) {
            // Outer reactive audio halo
            haloPaint.strokeWidth = context.dp(2).toFloat()
            val haloR = innerR + (maxR - innerR) * (0.35f + level * 0.65f)
            canvas.drawCircle(cx, cy, haloR, haloPaint)

            // Crisp active ring
            ringPaint.strokeWidth = context.dp(2).toFloat()
            canvas.drawCircle(cx, cy, innerR + context.dp(2), ringPaint)

            // Matte dark red inner disc
            discPaint.color = SIGNAL_REC_SOFT
            canvas.drawCircle(cx, cy, innerR, discPaint)

            // Rounded stop square
            val sq = innerR * 0.38f
            rect.set(cx - sq, cy - sq, cx + sq, cy + sq)
            canvas.drawRoundRect(rect, context.dp(5).toFloat(), context.dp(5).toFloat(), stopPaint)
        } else {
            // Idle vermilion signal disc
            discPaint.color = SIGNAL_REC
            canvas.drawCircle(cx, cy, innerR, discPaint)
        }
        super.onDraw(canvas)
    }
}

// ─────────────────────── Preferences & Shared Language ───────────────────────

object WatchPrefs {
    private val languages = linkedMapOf(
        "es" to "Español",
        "en" to "English",
        "pt" to "Português",
        "it" to "Italiano",
    )

    private fun prefs(context: Context) = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    fun languageCode(context: Context): String = prefs(context).getString("language", "es") ?: "es"
    fun languageName(context: Context): String = languages[languageCode(context)] ?: "Español"
    fun languageShort(context: Context): String = languageCode(context).uppercase(Locale.US)

    fun nextLanguage(context: Context): String {
        val codes = languages.keys.toList()
        val next = codes[(codes.indexOf(languageCode(context)).coerceAtLeast(0) + 1) % codes.size]
        prefs(context).edit().putString("language", next).apply()
        return next
    }

    fun autoRecordOnOpen(context: Context): Boolean = prefs(context).getBoolean("auto_record_open", false)
    fun setAutoRecordOnOpen(context: Context, value: Boolean) =
        prefs(context).edit().putBoolean("auto_record_open", value).apply()

    /** 0 = Manual, 2000 = 2 s, 3500 = 3.5 s */
    fun autoStopSilenceMs(context: Context): Int = prefs(context).getInt("auto_stop_ms", 0)
    fun cycleAutoStopSilenceMs(context: Context): Int {
        val next = when (autoStopSilenceMs(context)) {
            0 -> 2000
            2000 -> 3500
            else -> 0
        }
        prefs(context).edit().putInt("auto_stop_ms", next).apply()
        return next
    }

    fun autoStopLabel(context: Context): String = when (autoStopSilenceMs(context)) {
        2000 -> "2 s silencio"
        3500 -> "3.5 s silencio"
        else -> "Manual"
    }

    fun cleanFillers(context: Context): Boolean = prefs(context).getBoolean("clean_fillers", true)
    fun setCleanFillers(context: Context, value: Boolean) =
        prefs(context).edit().putBoolean("clean_fillers", value).apply()

    fun keyboardAutoSend(context: Context): Boolean = prefs(context).getBoolean("kb_auto_send", false)
    fun setKeyboardAutoSend(context: Context, value: Boolean) =
        prefs(context).edit().putBoolean("kb_auto_send", value).apply()

    /** Encodes language + cleanup + silence auto-stop for wear/native/src/lib.rs. */
    fun engineMode(context: Context, allowAutoStop: Boolean = true): String {
        val lang = languageCode(context)
        val clean = if (cleanFillers(context)) 1 else 0
        val stop = if (allowAutoStop) autoStopSilenceMs(context) else 0
        return "$lang|clean=$clean|autostop=$stop"
    }
}

// ─────────────────────── Rich Watch Notes Store (with v0.4.5 migration) ───────────────────────

data class WatchNote(
    val id: String,
    val text: String,
    val createdAt: Long,
    val durationSec: Int,
    val language: String,
    val pinned: Boolean = false,
    val synced: Boolean = false,
    val audioPath: String? = null,
) {
    val wordCount: Int
        get() = text.trim().split(Regex("\\s+")).count { it.isNotEmpty() }

    fun toJson(): JSONObject = JSONObject().apply {
        put("id", id)
        put("text", text)
        put("createdAt", createdAt)
        put("durationSec", durationSec)
        put("language", language)
        put("pinned", pinned)
        put("synced", synced)
        if (!audioPath.isNullOrBlank()) put("audioPath", audioPath)
    }

    companion object {
        fun fromJson(obj: JSONObject): WatchNote = WatchNote(
            id = obj.optString("id").ifBlank { UUID.randomUUID().toString() },
            text = obj.optString("text", ""),
            createdAt = obj.optLong("createdAt", System.currentTimeMillis()),
            durationSec = obj.optInt("durationSec", 0),
            language = obj.optString("language", "es"),
            pinned = obj.optBoolean("pinned", false),
            synced = obj.optBoolean("synced", false),
            audioPath = obj.optString("audioPath", "").ifBlank { null },
        )
    }
}

object NotesStore {
    private const val MAX_NOTES = 80
    private fun prefs(context: Context) = context.getSharedPreferences("notes", Context.MODE_PRIVATE)

    @Synchronized
    fun load(context: Context): List<WatchNote> {
        val raw = prefs(context).getString("items", "[]") ?: "[]"
        val arr = runCatching { JSONArray(raw) }.getOrDefault(JSONArray())
        val list = ArrayList<WatchNote>(arr.length())
        var migrated = false
        for (i in 0 until arr.length()) {
            val item = arr.opt(i)
            when (item) {
                is JSONObject -> {
                    val note = WatchNote.fromJson(item)
                    if (note.text.isNotBlank() || !note.audioPath.isNullOrBlank()) list.add(note)
                }
                is String -> {
                    if (item.isNotBlank()) {
                        list.add(
                            WatchNote(
                                id = UUID.randomUUID().toString(),
                                text = item,
                                createdAt = System.currentTimeMillis() - i * 60_000L,
                                durationSec = 0,
                                language = "es",
                            )
                        )
                        migrated = true
                    }
                }
            }
        }
        val sorted = list.sortedWith(compareByDescending<WatchNote> { it.pinned }.thenByDescending { it.createdAt })
        if (migrated) saveAll(context, sorted)
        return sorted
    }

    @Synchronized
    fun find(context: Context, id: String): WatchNote? = load(context).firstOrNull { it.id == id }

    @Synchronized
    fun add(
        context: Context,
        text: String,
        durationSec: Int,
        language: String,
        audioPath: String? = null,
    ): WatchNote {
        val note = WatchNote(
            id = UUID.randomUUID().toString(),
            text = text.trim(),
            createdAt = System.currentTimeMillis(),
            durationSec = durationSec.coerceAtLeast(1),
            language = language,
            audioPath = audioPath,
        )
        val next = listOf(note) + load(context)
        saveAll(context, next)
        refreshWatchSurfaces(context)
        return note
    }

    @Synchronized
    fun updateText(context: Context, noteId: String, newText: String, language: String): WatchNote? {
        val clean = newText.trim()
        var updated: WatchNote? = null
        val next = load(context).map { n ->
            if (n.id == noteId) {
                val m = n.copy(
                    text = clean.ifBlank { n.text },
                    language = language,
                    synced = false,
                )
                updated = m
                m
            } else n
        }
        saveAll(context, next)
        refreshWatchSurfaces(context)
        return updated
    }

    @Synchronized
    fun append(context: Context, noteId: String, extraText: String, extraDurationSec: Int): WatchNote? {
        val clean = extraText.trim()
        if (clean.isEmpty()) return find(context, noteId)
        var updated: WatchNote? = null
        val next = load(context).map { n ->
            if (n.id == noteId) {
                val sep = if (n.text.endsWith(".") || n.text.endsWith("!") || n.text.endsWith("?")) "\n" else " "
                val m = n.copy(
                    text = n.text + sep + clean,
                    durationSec = n.durationSec + extraDurationSec.coerceAtLeast(1),
                    synced = false,
                )
                updated = m
                m
            } else n
        }
        saveAll(context, next)
        refreshWatchSurfaces(context)
        return updated
    }

    @Synchronized
    fun togglePin(context: Context, noteId: String): WatchNote? {
        var updated: WatchNote? = null
        val next = load(context).map { n ->
            if (n.id == noteId) {
                val m = n.copy(pinned = !n.pinned)
                updated = m
                m
            } else n
        }
        saveAll(context, next)
        refreshWatchSurfaces(context)
        return updated
    }

    @Synchronized
    fun markSynced(context: Context, noteId: String) {
        val next = load(context).map { n -> if (n.id == noteId) n.copy(synced = true) else n }
        saveAll(context, next)
    }

    @Synchronized
    fun delete(context: Context, noteId: String) {
        val current = load(context)
        current.filter { it.id == noteId }.forEach { note ->
            note.audioPath?.let { path -> runCatching { File(path).delete() } }
        }
        val next = current.filterNot { it.id == noteId }
        saveAll(context, next)
        refreshWatchSurfaces(context)
    }

    @Synchronized
    private fun saveAll(context: Context, items: List<WatchNote>) {
        val sorted = items
            .sortedWith(compareByDescending<WatchNote> { it.pinned }.thenByDescending { it.createdAt })
            .take(MAX_NOTES)
        val arr = JSONArray()
        sorted.forEach { arr.put(it.toJson()) }
        prefs(context).edit().putString("items", arr.toString()).apply()
    }
}
