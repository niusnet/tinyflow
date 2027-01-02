package app.tinyflow.dictation

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import java.io.File
import java.util.UUID

/**
 * Foreground microphone service so watch recordings continue uninterrupted when the user
 * lowers their wrist or the screen dims (up to 30 minutes per session).
 */
class WatchRecordingService : Service(), DictationRecorder.Listener {

    data class Snapshot(
        val recording: Boolean = false,
        val processing: Boolean = false,
        val elapsedSec: Int = 0,
        val level: Float = 0f,
        val partial: String = "",
        val message: String? = null,
        val lastSavedNoteId: String? = null,
        val appendNoteId: String? = null,
    )

    companion object {
        private const val CHANNEL_ID = "higuaca_watch_rec"
        private const val NOTIF_ID = 4201
        private const val MAX_WATCH_RECORD_MS = 30 * 60 * 1000L // 30 minutes

        const val ACTION_START = "app.tinyflow.dictation.WATCH_START"
        const val ACTION_STOP = "app.tinyflow.dictation.WATCH_STOP"
        const val ACTION_CANCEL = "app.tinyflow.dictation.WATCH_CANCEL"
        const val EXTRA_APPEND_NOTE_ID = "append_note_id"

        var snapshot: Snapshot = Snapshot()
            private set

        val listeners = mutableSetOf<(Snapshot) -> Unit>()

        fun startRecording(context: Context, appendNoteId: String? = null) {
            val intent = Intent(context, WatchRecordingService::class.java).apply {
                action = ACTION_START
                if (appendNoteId != null) putExtra(EXTRA_APPEND_NOTE_ID, appendNoteId)
            }
            context.startForegroundService(intent)
        }

        fun stopRecording(context: Context, cancel: Boolean = false) {
            val intent = Intent(context, WatchRecordingService::class.java).apply {
                action = if (cancel) ACTION_CANCEL else ACTION_STOP
            }
            runCatching { context.startService(intent) }
        }

        private fun publish(next: Snapshot) {
            snapshot = next
            listeners.forEach { it(next) }
        }
    }

    private val main = Handler(Looper.getMainLooper())
    private var recorder: DictationRecorder? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private var startedAt = 0L
    private var stoppedAt = 0L
    private var activeLang = "es"
    private var appendNoteId: String? = null
    private var currentWavFile: File? = null

    private val ticker = object : Runnable {
        override fun run() {
            if (recorder?.recording == true) {
                val sec = ((SystemClock.elapsedRealtime() - startedAt) / 1000L).toInt()
                publish(snapshot.copy(elapsedSec = sec))
                main.postDelayed(this, 500L)
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_START -> begin(intent.getStringExtra(EXTRA_APPEND_NOTE_ID))
            ACTION_STOP -> recorder?.stop(false)
            ACTION_CANCEL -> recorder?.stop(true)
        }
        return START_NOT_STICKY
    }

    private fun begin(targetNoteId: String?) {
        if (recorder?.recording == true || recorder?.processing == true) return
        if (!canRecord()) {
            publish(Snapshot(message = "Permite el micrófono primero"))
            stopSelf()
            return
        }

        ensureNotificationChannel()
        val notif = buildNotification("Grabando con Higuaca…")
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(NOTIF_ID, notif)
        }

        acquireWakeLock()
        activeLang = WatchPrefs.languageCode(this)
        appendNoteId = targetNoteId
        startedAt = SystemClock.elapsedRealtime()
        stoppedAt = 0L

        val recordingsDir = File(filesDir, "recordings").apply { mkdirs() }
        val wavFile = File(recordingsDir, "${UUID.randomUUID()}.wav")
        currentWavFile = wavFile

        val baseMode = WatchPrefs.engineMode(this, allowAutoStop = true)
        val mode = "$baseMode|wav=${wavFile.absolutePath}"
        val rec = DictationRecorder(this, mode, this, maxDurationMs = MAX_WATCH_RECORD_MS)
        val err = rec.start()
        if (err != null) {
            runCatching { wavFile.delete() }
            currentWavFile = null
            releaseWakeLock()
            publish(Snapshot(message = err))
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return
        }

        recorder = rec
        publish(
            Snapshot(
                recording = true,
                processing = false,
                elapsedSec = 0,
                level = 0f,
                partial = "",
                message = null,
                appendNoteId = targetNoteId,
            )
        )
        main.removeCallbacks(ticker)
        main.postDelayed(ticker, 500L)
    }

    override fun onLevel(level: Float) {
        if (snapshot.recording) {
            publish(snapshot.copy(level = level))
        }
    }

    override fun onPartial(text: String) {
        if (snapshot.recording && text != snapshot.partial) {
            publish(snapshot.copy(partial = text))
        }
    }

    override fun onStopped(cancel: Boolean) {
        main.removeCallbacks(ticker)
        stoppedAt = SystemClock.elapsedRealtime()
        publish(
            snapshot.copy(
                recording = false,
                processing = !cancel,
                level = 0f,
                message = if (cancel) "Cancelado" else null,
            )
        )
    }

    override fun onResult(state: String, text: String) {
        if (state == "processing") {
            publish(snapshot.copy(recording = false, processing = true, level = 0f))
            return
        }
        main.removeCallbacks(ticker)
        val durationSec = ((SystemClock.elapsedRealtime() - startedAt) / 1000L).toInt().coerceAtLeast(1)
        val latencySec = if (stoppedAt > 0L) {
            ((SystemClock.elapsedRealtime() - stoppedAt) / 1000L).coerceAtLeast(0L)
        } else 0L

        val wav = currentWavFile
        val hasAudioFile = wav != null && wav.exists() && wav.length() > 44L
        val savedAudioPath = if (hasAudioFile) wav?.absolutePath else null

        val savedNote = when {
            state == "done" && text.isNotBlank() -> {
                val targetId = appendNoteId
                val note = if (targetId != null) {
                    // Append keeps the original note's audio; clean up the extra append clip
                    if (wav != null) runCatching { wav.delete() }
                    NotesStore.append(this, targetId, text, durationSec)
                        ?: NotesStore.add(this, text, durationSec, activeLang, null)
                } else {
                    NotesStore.add(this, text, durationSec, activeLang, savedAudioPath)
                }
                WatchSync.syncPending(this)
                note
            }
            state == "idle" && text != "Cancelado" && savedAudioPath != null && appendNoteId == null -> {
                // Preserve the recording even if 0 words were detected so the user can listen or re-transcribe.
                NotesStore.add(this, "(Audio sin texto detectado)", durationSec, activeLang, savedAudioPath)
            }
            else -> {
                if (wav != null) runCatching { wav.delete() }
                null
            }
        }

        val msg = when {
            savedNote != null && appendNoteId != null -> "Anexado ✓"
            savedNote != null && state != "done" -> "Audio guardado · toca para escuchar"
            savedNote != null && latencySec > 0L -> "Guardado ✓ · ${latencySec}s"
            savedNote != null -> "Guardado ✓"
            else -> text
        }

        recorder = null
        appendNoteId = null
        currentWavFile = null
        releaseWakeLock()
        publish(
            Snapshot(
                recording = false,
                processing = false,
                elapsedSec = 0,
                level = 0f,
                partial = "",
                message = msg,
                lastSavedNoteId = savedNote?.id,
            )
        )
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        main.removeCallbacks(ticker)
        recorder?.close()
        recorder = null
        releaseWakeLock()
        super.onDestroy()
    }

    private fun acquireWakeLock() {
        runCatching {
            val pm = getSystemService(PowerManager::class.java)
            wakeLock = pm?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Higuaca:WatchMic")?.apply {
                acquire(MAX_WATCH_RECORD_MS + 15_000L)
            }
        }
    }

    private fun releaseWakeLock() {
        runCatching {
            if (wakeLock?.isHeld == true) wakeLock?.release()
        }
        wakeLock = null
    }

    private fun ensureNotificationChannel() {
        val nm = getSystemService(NotificationManager::class.java) ?: return
        val ch = NotificationChannel(CHANNEL_ID, "Grabación de voz", NotificationManager.IMPORTANCE_LOW)
        ch.setShowBadge(false)
        nm.createNotificationChannel(ch)
    }

    private fun buildNotification(content: String): Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stopIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, WatchRecordingService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_mic)
            .setContentTitle("Higuaca")
            .setContentText(content)
            .setOngoing(true)
            .setContentIntent(openIntent)
            .addAction(Notification.Action.Builder(null, "Detener", stopIntent).build())
            .build()
    }
}
