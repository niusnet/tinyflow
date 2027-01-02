package app.tinyflow.dictation

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.widget.Toast
import androidx.annotation.Keep
import java.io.File
import java.io.RandomAccessFile
import java.util.UUID
import kotlin.concurrent.thread
import kotlin.math.abs

/**
 * Controls the native Android foreground session recorder from Tauri's MainActivity.
 * Actions:
 *   - "start|<optional title>"
 *   - "stop"
 *   - "cancel"
 *   - "status"
 */
fun MainActivity.controlSession(action: String): String {
    if (action == "status") {
        return if (SessionRecorderService.active) "recording" else "idle"
    }
    if (action == "stop") {
        if (!SessionRecorderService.active) return "idle"
        startService(Intent(this, SessionRecorderService::class.java).setAction(SessionRecorderService.ACTION_STOP))
        return "stopping"
    }
    if (action == "cancel") {
        if (!SessionRecorderService.active) return "idle"
        startService(Intent(this, SessionRecorderService::class.java).setAction(SessionRecorderService.ACTION_CANCEL))
        return "cancelling"
    }
    if (action == "start" || action.startsWith("start|")) {
        if (!canRecord()) {
            if (Build.VERSION.SDK_INT >= 33) {
                requestMicrophone(Manifest.permission.POST_NOTIFICATIONS)
            } else {
                requestMicrophone()
            }
            return "microphone"
        }
        if (SessionRecorderService.active) return "recording"
        val title = action.removePrefix("start").removePrefix("|").trim()
        val intent = Intent(this, SessionRecorderService::class.java).apply {
            this.action = SessionRecorderService.ACTION_START
            putExtra(SessionRecorderService.EXTRA_TITLE, title)
        }
        startForegroundService(intent)
        return "started"
    }
    return "unknown"
}

/**
 * Native Android foreground microphone recorder for full multi-minute/multi-hour sessions.
 *
 * Unlike WebView `getUserMedia` + `ScriptProcessorNode` (which switches Android into quiet VoIP
 * mode, throttles when the screen dims, and drops JSON IPC chunks), this service records directly
 * from `MediaRecorder.AudioSource.MIC` at 16 kHz mono PCM16 into a standalone `.wav` file on disk
 * while holding a `PARTIAL_WAKE_LOCK` — matching the fidelity of the stock Sound Recorder app.
 */
@Keep
class SessionRecorderService : Service() {
    companion object {
        const val ACTION_START = "app.tinyflow.dictation.SESSION_START"
        const val ACTION_STOP = "app.tinyflow.dictation.SESSION_STOP"
        const val ACTION_CANCEL = "app.tinyflow.dictation.SESSION_CANCEL"
        const val EXTRA_TITLE = "title"

        private const val CHANNEL_ID = "higuaca_session_recording"
        private const val NOTIFICATION_ID = 43
        private const val SAMPLE_RATE = 16000
        private const val MAX_DURATION_MS = 2L * 60L * 60L * 1000L // 2 hours safety cap

        @Volatile
        var active: Boolean = false
            private set
    }

    private external fun onProgress(level: Float, elapsedMs: Long)
    private external fun onCancelled()
    private external fun onError(message: String)
    private external fun completeSession(dataDir: String, wavPath: String, title: String, durationMs: Long)

    private val main = Handler(Looper.getMainLooper())
    private val notifications by lazy { requireNotNull(getSystemService(NotificationManager::class.java)) }

    @Volatile private var recording = false
    @Volatile private var cancelRequested = false
    private var audioRecord: AudioRecord? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private var captureThread: Thread? = null
    private var currentTitle: String = ""
    private var currentWavFile: File? = null
    private var startedAtMs: Long = 0L

    override fun onBind(intent: Intent?) = null

    override fun onCreate() {
        super.onCreate()
        notifications.createNotificationChannel(
            NotificationChannel(CHANNEL_ID, "Grabación de sesiones", NotificationManager.IMPORTANCE_LOW)
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                if (recording) {
                    cancelRequested = false
                    recording = false
                } else {
                    stopSelf()
                }
            }
            ACTION_CANCEL -> {
                cancelRequested = true
                recording = false
                if (captureThread == null) {
                    safeNative { onCancelled() }
                    stopSelf()
                }
            }
            ACTION_START -> {
                if (!recording) {
                    val title = intent.getStringExtra(EXTRA_TITLE)?.trim().orEmpty()
                    beginCapture(title)
                }
            }
            else -> {
                if (!recording) stopSelf()
            }
        }
        return START_NOT_STICKY
    }

    private fun beginCapture(title: String) {
        if (!canRecord()) {
            safeNative { onError("Permiso de micrófono no concedido") }
            stopSelf()
            return
        }

        try {
            System.loadLibrary("higuaca_lib")
        } catch (e: UnsatisfiedLinkError) {
            stopSelf()
            return
        }

        try {
            val notif = buildNotification("00:00")
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                startForeground(NOTIFICATION_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
            } else {
                startForeground(NOTIFICATION_ID, notif)
            }
        } catch (e: RuntimeException) {
            safeNative { onError("No se pudo iniciar la grabación en primer plano: ${e.message ?: "error"}") }
            stopSelf()
            return
        }

        val rec = openMicrophone()
        if (rec == null) {
            safeNative { onError("No se pudo abrir el micrófono del dispositivo") }
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return
        }

        val recordingsDir = File(filesDir, "recordings").apply { mkdirs() }
        val sessionUuid = UUID.randomUUID().toString()
        val wavFile = File(recordingsDir, "$sessionUuid.wav")

        currentTitle = title
        currentWavFile = wavFile
        audioRecord = rec
        cancelRequested = false
        recording = true
        active = true
        startedAtMs = System.currentTimeMillis()

        acquireWakeLock()

        captureThread = thread(name = "Higuaca session WAV recorder") {
            recordLoop(rec, wavFile, title)
        }
    }

    private fun openMicrophone(): AudioRecord? {
        val channel = AudioFormat.CHANNEL_IN_MONO
        val format = AudioFormat.ENCODING_PCM_16BIT
        val minBuf = AudioRecord.getMinBufferSize(SAMPLE_RATE, channel, format)
        val bufSize = maxOf(minBuf * 4, 16384)
        for (audioSrc in intArrayOf(MediaRecorder.AudioSource.MIC, MediaRecorder.AudioSource.VOICE_RECOGNITION)) {
            val candidate = try {
                AudioRecord(audioSrc, SAMPLE_RATE, channel, format, bufSize)
            } catch (_: RuntimeException) {
                null
            }
            if (candidate != null && candidate.state == AudioRecord.STATE_INITIALIZED) {
                return candidate
            }
            candidate?.release()
        }
        return null
    }

    private fun recordLoop(rec: AudioRecord, wavFile: File, title: String) {
        var raf: RandomAccessFile? = null
        var totalDataBytes = 0L
        var lastNotifSec = -1L
        var lastHeaderFlushBytes = 0L

        try {
            raf = RandomAccessFile(wavFile, "rw")
            raf.setLength(0L)
            writeWavHeader(raf, 0L)

            rec.startRecording()
            if (rec.recordingState != AudioRecord.RECORDSTATE_RECORDING) {
                throw IllegalStateException("AudioRecord no inició la grabación")
            }

            // 1600 samples @ 16 kHz = 100 ms chunks -> crisp live level meter & timer
            val shorts = ShortArray(1600)
            val bytes = ByteArray(shorts.size * 2)

            while (recording) {
                val n = try {
                    rec.read(shorts, 0, shorts.size)
                } catch (_: IllegalStateException) {
                    -1
                }
                if (n <= 0) {
                    if (!recording) break
                    continue
                }

                var peak = 0
                var bi = 0
                for (i in 0 until n) {
                    val s = shorts[i].toInt()
                    val a = abs(s)
                    if (a > peak) peak = a
                    bytes[bi++] = (s and 0xFF).toByte()
                    bytes[bi++] = ((s ushr 8) and 0xFF).toByte()
                }
                raf.write(bytes, 0, n * 2)
                totalDataBytes += (n * 2).toLong()

                val elapsedMs = System.currentTimeMillis() - startedAtMs
                val level = (peak / 12000f).coerceIn(0f, 1f)
                safeNative { onProgress(level, elapsedMs) }

                // Periodically update WAV header every ~64 KB (~2 seconds) for crash safety
                if (totalDataBytes - lastHeaderFlushBytes >= 65536L) {
                    patchWavHeaderSizes(raf, totalDataBytes)
                    lastHeaderFlushBytes = totalDataBytes
                }

                val elapsedSec = elapsedMs / 1000L
                if (elapsedSec != lastNotifSec) {
                    lastNotifSec = elapsedSec
                    val label = formatMmSs(elapsedSec)
                    main.post {
                        if (recording) {
                            runCatching { notifications.notify(NOTIFICATION_ID, buildNotification(label)) }
                        }
                    }
                }

                if (elapsedMs >= MAX_DURATION_MS) {
                    recording = false
                    break
                }
            }

            // Finalize WAV header cleanly
            patchWavHeaderSizes(raf, totalDataBytes)
            raf.fd.sync()
            raf.close()
            raf = null
        } catch (e: Exception) {
            runCatching { raf?.close() }
            runCatching { wavFile.delete() }
            releaseHardware()
            active = false
            safeNative { onError("Error grabando audio: ${e.message ?: "fallo de micrófono"}") }
            main.post {
                Toast.makeText(this, "Error grabando audio de la sesión", Toast.LENGTH_SHORT).show()
                stopSelf()
            }
            return
        }

        releaseHardware()
        active = false

        val finalDurationMs = ((totalDataBytes / 2L) * 1000L) / SAMPLE_RATE.toLong()

        if (cancelRequested) {
            runCatching { wavFile.delete() }
            safeNative { onCancelled() }
            main.post { stopSelf() }
            return
        }

        // Hand off the saved .wav file to Rust for normalized full-file transcription & session storage.
        // Rust reads/copies the WAV into Storage::recordings_dir() so the user can always play or re-transcribe it.
        safeNative {
            completeSession(dataDir.absolutePath, wavFile.absolutePath, title, finalDurationMs)
        }
        main.post { stopSelf() }
    }

    private fun releaseHardware() {
        val rec = audioRecord
        audioRecord = null
        if (rec != null) {
            runCatching { rec.stop() }
            runCatching { rec.release() }
        }
        releaseWakeLock()
        main.post {
            runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
        }
    }

    private fun acquireWakeLock() {
        runCatching {
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            val wl = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Higuaca:SessionRecorder")
            wl.setReferenceCounted(false)
            wl.acquire(MAX_DURATION_MS + 60_000L)
            wakeLock = wl
        }
    }

    private fun releaseWakeLock() {
        val wl = wakeLock
        wakeLock = null
        if (wl != null && wl.isHeld) {
            runCatching { wl.release() }
        }
    }

    private fun buildNotification(elapsedText: String): Notification {
        val stopIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, SessionRecorderService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_btn_speak_now)
            .setContentTitle("Higuaca · Grabando sesión ($elapsedText)")
            .setContentText("Audio WAV local guardado en tiempo real")
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .addAction(Notification.Action.Builder(null, "Detener y transcribir", stopIntent).build())
            .build()
    }

    private fun writeWavHeader(raf: RandomAccessFile, dataBytes: Long) {
        val riffSize = (36L + dataBytes).coerceAtMost(0xFFFFFFFFL)
        val byteRate = SAMPLE_RATE * 2
        val header = ByteArray(44)
        // "RIFF"
        header[0] = 'R'.code.toByte(); header[1] = 'I'.code.toByte(); header[2] = 'F'.code.toByte(); header[3] = 'F'.code.toByte()
        putLe32(header, 4, riffSize)
        // "WAVE"
        header[8] = 'W'.code.toByte(); header[9] = 'A'.code.toByte(); header[10] = 'V'.code.toByte(); header[11] = 'E'.code.toByte()
        // "fmt "
        header[12] = 'f'.code.toByte(); header[13] = 'm'.code.toByte(); header[14] = 't'.code.toByte(); header[15] = ' '.code.toByte()
        putLe32(header, 16, 16L) // PCM fmt chunk size
        putLe16(header, 20, 1)   // AudioFormat = PCM
        putLe16(header, 22, 1)   // NumChannels = Mono
        putLe32(header, 24, SAMPLE_RATE.toLong())
        putLe32(header, 28, byteRate.toLong())
        putLe16(header, 32, 2)   // BlockAlign
        putLe16(header, 34, 16)  // BitsPerSample
        // "data"
        header[36] = 'd'.code.toByte(); header[37] = 'a'.code.toByte(); header[38] = 't'.code.toByte(); header[39] = 'a'.code.toByte()
        putLe32(header, 40, dataBytes.coerceAtMost(0xFFFFFFFFL))
        raf.seek(0L)
        raf.write(header)
    }

    private fun patchWavHeaderSizes(raf: RandomAccessFile, dataBytes: Long) {
        val pos = raf.filePointer
        val riffSize = (36L + dataBytes).coerceAtMost(0xFFFFFFFFL)
        val tmp = ByteArray(4)
        putLe32(tmp, 0, riffSize)
        raf.seek(4L)
        raf.write(tmp)
        putLe32(tmp, 0, dataBytes.coerceAtMost(0xFFFFFFFFL))
        raf.seek(40L)
        raf.write(tmp)
        raf.seek(pos)
    }

    private fun putLe16(buf: ByteArray, offset: Int, value: Int) {
        buf[offset] = (value and 0xFF).toByte()
        buf[offset + 1] = ((value ushr 8) and 0xFF).toByte()
    }

    private fun putLe32(buf: ByteArray, offset: Int, value: Long) {
        buf[offset] = (value and 0xFFL).toByte()
        buf[offset + 1] = ((value ushr 8) and 0xFFL).toByte()
        buf[offset + 2] = ((value ushr 16) and 0xFFL).toByte()
        buf[offset + 3] = ((value ushr 24) and 0xFFL).toByte()
    }

    private fun formatMmSs(totalSec: Long): String {
        val m = totalSec / 60L
        val s = totalSec % 60L
        return "%02d:%02d".format(m, s)
    }

    private inline fun safeNative(block: () -> Unit) {
        try {
            block()
        } catch (_: Throwable) {
        }
    }

    override fun onDestroy() {
        recording = false
        active = false
        releaseHardware()
        main.removeCallbacksAndMessages(null)
        super.onDestroy()
    }
}
