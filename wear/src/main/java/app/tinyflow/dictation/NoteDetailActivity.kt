package app.tinyflow.dictation

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.media.MediaPlayer
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.annotation.Keep
import java.io.File
import kotlin.concurrent.thread

@Keep
object WatchTranscribe {
    init {
        System.loadLibrary("higuaca_lib")
    }

    @Keep
    external fun transcribeWav(dataDir: String, wavPath: String, mode: String): String
}

/**
 * Full round-friendly note reader & action view:
 * Read with rotary crown, listen to original WAV audio, re-transcribe locally, append voice,
 * send to phone over Bluetooth, pin, copy, or delete.
 */
class NoteDetailActivity : Activity() {
    companion object {
        const val EXTRA_NOTE_ID = "note_id"
    }

    private val main = Handler(Looper.getMainLooper())
    private var noteId: String = ""
    private var confirmDelete = false
    private var player: MediaPlayer? = null
    private var playing = false
    private var retranscribing = false

    private lateinit var metaView: TextView
    private lateinit var syncBadge: TextView
    private lateinit var bodyView: TextView
    private lateinit var playBtn: TextView
    private lateinit var retranscribeBtn: TextView
    private lateinit var syncBtn: TextView
    private lateinit var pinBtn: TextView
    private lateinit var deleteBtn: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        noteId = intent.getStringExtra(EXTRA_NOTE_ID) ?: ""
        if (NotesStore.find(this, noteId) == null) {
            finish()
            return
        }

        val hPad = roundHorizontalPad()

        metaView = label(this, 11f, INK_MUTED, mono = true).apply {
            gravity = Gravity.CENTER
        }
        syncBadge = label(this, 11f, SIGNAL_OK, mono = true).apply {
            gravity = Gravity.CENTER
        }
        bodyView = label(this, 15f, INK_PRIMARY).apply {
            gravity = Gravity.START
            setLineSpacing(dp(3).toFloat(), 1f)
        }

        playBtn = actionPill("▶ Escuchar audio", BG_ELEVATED, INK_PRIMARY) {
            toggleAudioPlayback()
        }

        retranscribeBtn = actionPill("↻ Re-transcribir", BG_SURFACE, INK_PRIMARY) {
            runRetranscribe()
        }

        val appendBtn = actionPill("Anexar voz", SIGNAL_REC, 0xFFFFFFFF.toInt()) {
            stopPlayback()
            startActivity(
                Intent(this, MainActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                    .putExtra(MainActivity.EXTRA_APPEND_NOTE_ID, noteId)
            )
            finish()
        }

        syncBtn = actionPill("Enviar al teléfono", BG_ELEVATED, INK_PRIMARY) {
            val current = NotesStore.find(this, noteId) ?: return@actionPill
            syncBtn.text = "Enviando…"
            syncBtn.isEnabled = false
            WatchSync.sendNote(this, current) { ok, msg ->
                syncBtn.isEnabled = true
                Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
                render()
                if (!ok) syncBtn.text = "Reintentar envío"
            }
        }

        pinBtn = actionPill("Fijar nota", BG_SURFACE, INK_PRIMARY) {
            NotesStore.togglePin(this, noteId)
            render()
        }

        val copyBtn = actionPill("Copiar", BG_SURFACE, INK_PRIMARY) {
            val current = NotesStore.find(this, noteId) ?: return@actionPill
            getSystemService(ClipboardManager::class.java)
                ?.setPrimaryClip(ClipData.newPlainText("Higuaca", current.text))
            Toast.makeText(this, "Copiado", Toast.LENGTH_SHORT).show()
        }

        deleteBtn = actionPill("Eliminar", SIGNAL_REC_SOFT, SIGNAL_REC) {
            if (!confirmDelete) {
                confirmDelete = true
                deleteBtn.text = "¿Confirmar eliminar?"
            } else {
                stopPlayback()
                NotesStore.delete(this, noteId)
                Toast.makeText(this, "Nota eliminada", Toast.LENGTH_SHORT).show()
                finish()
            }
        }

        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(BG_WATCH)
            setPadding(hPad, dp(22), hPad, dp(48))
            addView(metaView, MATCH_PARENT, WRAP_CONTENT)
            addView(
                syncBadge,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(2) },
            )
            addView(
                hairline(context),
                LinearLayout.LayoutParams(MATCH_PARENT, maxOf(1, dp(1))).apply {
                    topMargin = dp(10)
                    bottomMargin = dp(10)
                },
            )
            addView(bodyView, MATCH_PARENT, WRAP_CONTENT)
            addView(
                playBtn,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(14) },
            )
            addView(
                retranscribeBtn,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) },
            )
            addView(
                appendBtn,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(10) },
            )
            addView(
                syncBtn,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) },
            )
            addView(
                pinBtn,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) },
            )
            addView(
                copyBtn,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) },
            )
            addView(
                deleteBtn,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) },
            )
        }

        setContentView(
            ScrollView(this).apply {
                setBackgroundColor(BG_WATCH)
                isVerticalScrollBarEnabled = true
                addView(content)
                isFocusable = true
                isFocusableInTouchMode = true
                requestFocus()
            }
        )
        render()
    }

    override fun onResume() {
        super.onResume()
        render()
    }

    override fun onStop() {
        stopPlayback()
        super.onStop()
    }

    override fun onDestroy() {
        stopPlayback()
        super.onDestroy()
    }

    private fun toggleAudioPlayback() {
        if (playing) {
            stopPlayback()
            return
        }
        val note = NotesStore.find(this, noteId) ?: return
        val path = note.audioPath
        if (path.isNullOrBlank() || !File(path).exists()) {
            Toast.makeText(this, "Audio original no disponible", Toast.LENGTH_SHORT).show()
            render()
            return
        }
        stopPlayback()
        try {
            val mp = MediaPlayer().apply {
                setDataSource(path)
                setOnCompletionListener {
                    main.post { stopPlayback() }
                }
                setOnErrorListener { _, _, _ ->
                    main.post {
                        stopPlayback()
                        Toast.makeText(this@NoteDetailActivity, "No se pudo reproducir el audio", Toast.LENGTH_SHORT).show()
                    }
                    true
                }
                prepare()
                start()
            }
            player = mp
            playing = true
            render()
        } catch (_: Exception) {
            stopPlayback()
            Toast.makeText(this, "Error abriendo audio WAV", Toast.LENGTH_SHORT).show()
        }
    }

    private fun stopPlayback() {
        val mp = player
        player = null
        playing = false
        if (mp != null) {
            runCatching { if (mp.isPlaying) mp.stop() }
            runCatching { mp.release() }
        }
        if (::playBtn.isInitialized) render()
    }

    private fun runRetranscribe() {
        if (retranscribing) return
        val note = NotesStore.find(this, noteId) ?: return
        val path = note.audioPath
        if (path.isNullOrBlank() || !File(path).exists()) {
            Toast.makeText(this, "No hay archivo WAV guardado", Toast.LENGTH_SHORT).show()
            return
        }
        stopPlayback()
        retranscribing = true
        render()

        val lang = WatchPrefs.languageCode(this)
        val mode = WatchPrefs.engineMode(this, allowAutoStop = false)
        val dirPath = dataDir.absolutePath

        thread(name = "Higuaca watch retranscribe") {
            val result = try {
                WatchTranscribe.transcribeWav(dirPath, path, mode)
            } catch (e: Throwable) {
                "ERR:${e.message ?: "error"}"
            }
            main.post {
                retranscribing = false
                if (result.startsWith("ERR:")) {
                    Toast.makeText(this, result.removePrefix("ERR:"), Toast.LENGTH_SHORT).show()
                } else if (result.isBlank()) {
                    Toast.makeText(this, "Sin voz detectada en el audio", Toast.LENGTH_SHORT).show()
                } else {
                    NotesStore.updateText(this, noteId, result, lang)
                    Toast.makeText(this, "Transcripción actualizada ✓", Toast.LENGTH_SHORT).show()
                }
                render()
            }
        }
    }

    private fun render() {
        val note = NotesStore.find(this, noteId)
        if (note == null) {
            finish()
            return
        }
        val hasAudio = !note.audioPath.isNullOrBlank() && File(note.audioPath).exists()
        val dur = if (note.durationSec > 0) " · ${formatDuration(note.durationSec)}" else ""
        metaView.text = "${formatRelative(note.createdAt)}$dur · ${note.language.uppercase()} · ${note.wordCount}p"
        syncBadge.text = when {
            note.synced -> "Sincronizado con teléfono ✓"
            hasAudio -> "Audio WAV guardado en reloj"
            else -> "Guardado en reloj"
        }
        syncBadge.setTextColor(if (note.synced) SIGNAL_OK else INK_MUTED)
        bodyView.text = note.text

        playBtn.visibility = if (hasAudio) View.VISIBLE else View.GONE
        playBtn.text = if (playing) "■ Detener audio" else "▶ Escuchar audio"

        retranscribeBtn.visibility = if (hasAudio) View.VISIBLE else View.GONE
        retranscribeBtn.isEnabled = !retranscribing
        retranscribeBtn.text = if (retranscribing) "Transcribiendo…" else "↻ Re-transcribir (${WatchPrefs.languageShort(this)})"

        syncBtn.text = if (note.synced) "Reenviar al teléfono" else "Enviar al teléfono"
        pinBtn.text = if (note.pinned) "★ Quitar fijado" else "☆ Fijar arriba"
    }

    private fun actionPill(text: String, bg: Int, fg: Int, onClick: () -> Unit): TextView =
        label(this, 13f, fg, bold = true).apply {
            this.text = text
            minHeight = dp(42)
            setPadding(dp(12), dp(8), dp(12), dp(8))
            background = surface(bg, dp(21).toFloat(), LINE_SUBTLE, maxOf(1, dp(1)))
            onTap(onClick)
        }
}
