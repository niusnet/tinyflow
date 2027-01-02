package app.tinyflow.dictation

import android.Manifest
import android.animation.ValueAnimator
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.widget.Toast
import androidx.annotation.Keep
import kotlin.concurrent.thread
import kotlin.math.abs

val CORAL = Color.rgb(255, 137, 102)

fun Context.canRecord() =
    checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

fun MainActivity.requestMicrophone(vararg extra: String) {
    requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO, *extra)) {
        if (!canRecord()) {
            Toast.makeText(this, "Permite el micrófono en Ajustes de Android → Higuaca", Toast.LENGTH_LONG).show()
        }
    }
}

fun EditorInfo?.isPassword() = when ((this?.inputType ?: 0) and (InputType.TYPE_MASK_CLASS or InputType.TYPE_MASK_VARIATION)) {
    InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD,
    InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
    InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
    InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD -> true
    else -> false
}

/** Types the dictation at the cursor, separated from the word before it. */
fun InputConnection.insertDictation(text: String): Boolean {
    val before = getTextBeforeCursor(1, 0)?.lastOrNull()
    val space = if (before == null || before.isWhitespace() || before in "([{¿¡\"'«“‘/@#-") "" else " "
    return commitText(space + text, 1)
}

/**
 * Feeds the microphone to the Rust engine for the global pill, the voice keyboard and the watch app (wear/).
 * Every method and callback except the native ones runs on the main thread.
 */
@Keep
class DictationRecorder(
    private val context: Context,
    private val mode: String,
    private val listener: Listener,
    private val maxDurationMs: Long = 120_000L,
) {
    interface Listener {
        fun onLevel(level: Float)
        /** Live partial transcript emitted while still speaking (optional). */
        fun onPartial(text: String) {}
        /** The microphone is off and the engine is finishing or cancelling. */
        fun onStopped(cancel: Boolean)
        /** [state] is processing, done, idle or error. */
        fun onResult(state: String, text: String)
    }

    private external fun begin(mode: String, dataDir: String): String?
    private external fun push(samples: ShortArray, count: Int): Boolean
    private external fun finish(cancel: Boolean)

    private val main = Handler(Looper.getMainLooper())
    @Volatile private var mic: AudioRecord? = null
    private var closed = false
    private val timeout = Runnable { stop(false) }

    val recording get() = mic != null
    var processing = false
        private set

    /** Returns the reason when it cannot record. */
    fun start(): String? {
        // The keyboard can start the process without TauriActivity, which loads the library.
        System.loadLibrary("higuaca_lib")
        begin(mode, context.dataDir.absolutePath)?.let { return it }
        try {
            val channel = AudioFormat.CHANNEL_IN_MONO
            val format = AudioFormat.ENCODING_PCM_16BIT
            val size = AudioRecord.getMinBufferSize(16000, channel, format)
            val bufSize = maxOf(size * 2, 16384)
            // Prefer AudioSource.MIC (same recorder-grade capture as the stock Sound Recorder app);
            // VOICE_RECOGNITION attenuates gain heavily on many Android phones and Wear OS watches.
            var source: AudioRecord? = null
            for (audioSrc in intArrayOf(MediaRecorder.AudioSource.MIC, MediaRecorder.AudioSource.VOICE_RECOGNITION)) {
                val candidate = try {
                    AudioRecord(audioSrc, 16000, channel, format, bufSize)
                } catch (_: RuntimeException) {
                    null
                }
                if (candidate != null && candidate.state == AudioRecord.STATE_INITIALIZED) {
                    source = candidate
                    break
                }
                candidate?.release()
            }
            val activeSource = source ?: throw IllegalStateException("AudioRecord init failed")
            mic = activeSource
            activeSource.startRecording()
            check(activeSource.recordingState == AudioRecord.RECORDSTATE_RECORDING)
            if (maxDurationMs > 0L) main.postDelayed(timeout, maxDurationMs)
            thread(name = "Higuaca microphone") { read(activeSource) }
            return null
        } catch (e: RuntimeException) {
            release()
            finish(true)
            return "Micrófono no disponible"
        }
    }

    private fun read(source: AudioRecord) {
        val samples = ShortArray(1280)
        while (mic === source) {
            val n = try { source.read(samples, 0, samples.size) } catch (_: IllegalStateException) { -1 }
            if (mic !== source) break
            if (n <= 0 || !push(samples, n)) {
                main.post { if (mic === source) stop(true) }
                break
            }
            val peak = (0 until n).maxOf { abs(samples[it].toInt()) }
            main.post { if (mic === source) listener.onLevel(peak / 12000f) }
        }
    }

    fun stop(cancel: Boolean) {
        if (!recording) return
        release()
        processing = true
        listener.onStopped(cancel)
        finish(cancel)
    }

    fun close() {
        closed = true
        if (recording) {
            release()
            finish(true)
        }
        main.removeCallbacksAndMessages(null)
    }

    private fun release() {
        main.removeCallbacks(timeout)
        val source = mic ?: return
        mic = null
        runCatching { source.stop() }
        source.release()
    }

    // Called from the native recognizer, including when no activity exists.
    fun onDictation(state: String, text: String) {
        main.post {
            if (closed) return@post
            if (state == "partial") {
                listener.onPartial(text)
                return@post
            }
            release()
            processing = state == "processing"
            listener.onResult(state, text)
        }
    }
}

class Wave(context: Context) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = CORAL
        strokeCap = Paint.Cap.ROUND
    }
    private var level = 0f
    private val meter = ValueAnimator().apply {
        duration = 95
        addUpdateListener { level = it.animatedValue as Float; invalidate() }
    }
    fun update(peak: Float) {
        meter.cancel()
        meter.setFloatValues(level, peak.coerceIn(0f, 1f))
        meter.start()
    }
    override fun onDetachedFromWindow() {
        meter.cancel()
        super.onDetachedFromWindow()
    }
    override fun onDraw(canvas: Canvas) {
        paint.strokeWidth = width / 18f
        for (i in -3..3) {
            val x = width * (.5f + i * .105f)
            val half = height * (.04f + (.12f + level * .23f) * (1 - abs(i) / 3.5f))
            canvas.drawLine(x, height / 2f - half, x, height / 2f + half, paint)
        }
    }
}
