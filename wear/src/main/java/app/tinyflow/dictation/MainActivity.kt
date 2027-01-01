package app.tinyflow.dictation

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextClock
import android.widget.TextView

/**
 * Higuaca Wear OS Studio:
 * - Round-bezel clock + language switcher
 * - Reactive Braun/Higuaca record dial with live timer & streaming partial preview
 * - Background-safe recording via WatchRecordingService
 * - Rotary-scrollable rich notes list + dedicated detail & settings screens
 */
class MainActivity : Activity() {
    companion object {
        const val EXTRA_AUTO_START = "auto_start"
        const val EXTRA_APPEND_NOTE_ID = "append_note_id"
    }

    private var onPermission: (() -> Unit)? = null
    private var pendingAutoStart = false
    private var pendingAppendNoteId: String? = null
    private var lastRenderedNoteId: String? = null

    private lateinit var languageChip: TextView
    private lateinit var dial: WatchRecordDial
    private lateinit var timerLabel: TextView
    private lateinit var livePreview: TextView
    private lateinit var cancelChip: TextView
    private lateinit var notesCue: TextView
    private lateinit var notesContainer: LinearLayout
    private lateinit var scroll: ScrollView

    private val app get() = application as WatchApp
    private val serviceListener: (WatchRecordingService.Snapshot) -> Unit = { snap ->
        render(snap)
        if (snap.lastSavedNoteId != null && snap.lastSavedNoteId != lastRenderedNoteId) {
            lastRenderedNoteId = snap.lastSavedNoteId
            showNotes()
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        handleIntent(intent, isLaunch = true)

        val hPad = roundHorizontalPad()
        val screenH = resources.displayMetrics.heightPixels

        val clock = TextClock(this).apply {
            format24Hour = "HH:mm"
            format12Hour = "h:mm"
            textSize = 11.5f
            setTextColor(INK_MUTED)
            gravity = Gravity.CENTER
        }

        languageChip = label(this, 11.5f, INK_SECONDARY, bold = true, mono = true).apply {
            setPadding(dp(10), dp(4), dp(10), dp(4))
            background = surface(BG_SURFACE, dp(14).toFloat(), LINE_SUBTLE, maxOf(1, dp(1)))
            onTap {
                WatchPrefs.nextLanguage(this@MainActivity)
                refreshWatchSurfaces(this@MainActivity)
                render(WatchRecordingService.snapshot)
            }
        }

        dial = WatchRecordDial(this).apply {
            onTap(::toggleRecord)
        }

        timerLabel = label(this, 12.5f, SIGNAL_REC, bold = true, mono = true).apply {
            visibility = View.GONE
        }

        livePreview = label(this, 13f, INK_SECONDARY).apply {
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.START
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }

        cancelChip = label(this, 11.5f, INK_SECONDARY).apply {
            text = "Cancelar"
            setPadding(dp(12), dp(5), dp(12), dp(5))
            background = surface(BG_SURFACE, dp(16).toFloat(), LINE_SUBTLE, maxOf(1, dp(1)))
            onTap { WatchRecordingService.stopRecording(this@MainActivity, cancel = true) }
        }

        notesCue = label(this, 11f, INK_MUTED, mono = true)

        // First viewport: fits cleanly inside round display
        val hero = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(hPad, dp(10), hPad, dp(8))
            addView(clock, WRAP_CONTENT, WRAP_CONTENT)
            addView(
                languageChip,
                LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(4) },
            )
            addView(
                dial,
                LinearLayout.LayoutParams(dp(86), dp(86)).apply { topMargin = dp(6) },
            )
            addView(
                timerLabel,
                LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(4) },
            )
            addView(
                livePreview,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(4) },
            )
            addView(
                cancelChip,
                LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(6) },
            )
            addView(
                notesCue,
                LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { topMargin = dp(4) },
            )
        }

        notesContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(hPad, dp(4), hPad, dp(44))
        }

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(BG_WATCH)
            addView(hero, MATCH_PARENT, screenH - dp(8))
            addView(notesContainer, MATCH_PARENT, WRAP_CONTENT)
        }

        scroll = ScrollView(this).apply {
            setBackgroundColor(BG_WATCH)
            isVerticalScrollBarEnabled = true
            addView(root)
            isFocusable = true
            isFocusableInTouchMode = true
            requestFocus()
        }
        setContentView(scroll)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent, isLaunch = false)
        tryPendingAutoStart()
    }

    private fun handleIntent(intent: Intent?, isLaunch: Boolean) {
        val appendId = intent?.getStringExtra(EXTRA_APPEND_NOTE_ID)
        val autoFromExtra = intent?.getBooleanExtra(EXTRA_AUTO_START, false) == true
        if (appendId != null) {
            pendingAppendNoteId = appendId
            pendingAutoStart = true
        } else if (autoFromExtra || (isLaunch && WatchPrefs.autoRecordOnOpen(this))) {
            pendingAutoStart = true
        }
    }

    override fun onStart() {
        super.onStart()
        app.onModel += ::onModelUpdate
        WatchRecordingService.listeners += serviceListener
        showNotes()
        render(WatchRecordingService.snapshot)
        tryPendingAutoStart()
    }

    override fun onStop() {
        super.onStop()
        app.onModel -= ::onModelUpdate
        WatchRecordingService.listeners -= serviceListener
        // Intentionally DO NOT stop WatchRecordingService here so recording continues when wrist lowers!
    }

    private fun onModelUpdate() {
        render(WatchRecordingService.snapshot)
        tryPendingAutoStart()
    }

    private fun tryPendingAutoStart() {
        if (!pendingAutoStart) return
        if (app.modelState != "") return
        val snap = WatchRecordingService.snapshot
        if (snap.recording || snap.processing) {
            pendingAutoStart = false
            return
        }
        pendingAutoStart = false
        val targetAppend = pendingAppendNoteId
        pendingAppendNoteId = null
        scroll.smoothScrollTo(0, 0)
        startWithPermissionCheck(targetAppend)
    }

    fun requestPermissions(permissions: Array<String>, done: () -> Unit) {
        onPermission = done
        requestPermissions(permissions, 1)
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<String>, results: IntArray) {
        super.onRequestPermissionsResult(code, permissions, results)
        onPermission?.invoke()
        onPermission = null
        render(WatchRecordingService.snapshot)
    }

    private fun toggleRecord() {
        val snap = WatchRecordingService.snapshot
        if (snap.recording) {
            WatchRecordingService.stopRecording(this, cancel = false)
        } else if (!snap.processing) {
            startWithPermissionCheck(null)
        }
    }

    private fun startWithPermissionCheck(appendNoteId: String?) {
        if (!canRecord()) {
            val extra = if (Build.VERSION.SDK_INT >= 33) {
                arrayOf(Manifest.permission.POST_NOTIFICATIONS)
            } else emptyArray()
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO, *extra)) {
                if (canRecord()) WatchRecordingService.startRecording(this, appendNoteId)
            }
            return
        }
        WatchRecordingService.startRecording(this, appendNoteId)
    }

    private fun render(snap: WatchRecordingService.Snapshot) {
        val model = app.modelState
        val idle = !snap.recording && !snap.processing

        dial.show(snap.recording, snap.recording || (idle && model == ""))
        if (snap.recording) dial.updateLevel(snap.level)

        val langText = "${WatchPrefs.languageShort(this)} · ${WatchPrefs.languageName(this)}"
        languageChip.text = langText
        languageChip.visibility = if (idle) View.VISIBLE else View.GONE

        if (snap.recording) {
            timerLabel.visibility = View.VISIBLE
            val suffix = if (snap.appendNoteId != null) " · anexando" else ""
            timerLabel.text = "${formatDuration(snap.elapsedSec)}$suffix"
        } else {
            timerLabel.visibility = View.GONE
        }

        cancelChip.visibility = if (snap.recording) View.VISIBLE else View.GONE

        val notesCount = NotesStore.load(this).size
        notesCue.visibility = if (idle) View.VISIBLE else View.GONE
        notesCue.text = if (notesCount > 0) "↓ $notesCount notas · Ajustes" else "↓ Ajustes"

        livePreview.setTextColor(if (snap.recording && snap.partial.isNotBlank()) INK_PRIMARY else INK_SECONDARY)
        livePreview.text = when {
            snap.recording && snap.partial.isNotBlank() -> snap.partial
            snap.recording -> "Escuchando…"
            snap.processing -> "Transcribiendo…"
            model == null -> "Preparando modelo…"
            model != "" -> model
            snap.message != null -> snap.message
            else -> "Toca para dictar"
        }

        if (snap.recording) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }

    private fun showNotes() {
        notesContainer.removeAllViews()
        val saved = NotesStore.load(this)

        if (saved.isNotEmpty()) {
            notesContainer.addView(
                label(this, 10.5f, INK_MUTED, bold = true, mono = true).apply {
                    text = "NOTAS (${saved.size})"
                    gravity = Gravity.START
                },
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = dp(6) },
            )

            for (note in saved) {
                notesContainer.addView(
                    buildNoteCard(note),
                    LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = dp(8) },
                )
            }
        }

        // Settings entry button
        notesContainer.addView(
            label(this, 13f, INK_PRIMARY, bold = true).apply {
                text = "Ajustes del reloj"
                minHeight = dp(44)
                setPadding(dp(12), dp(8), dp(12), dp(8))
                background = surface(BG_ELEVATED, dp(22).toFloat(), LINE_SUBTLE, maxOf(1, dp(1)))
                onTap { startActivity(Intent(this@MainActivity, WatchSettingsActivity::class.java)) }
            },
            LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(8) },
        )
    }

    private fun buildNoteCard(note: WatchNote): View {
        val metaParts = buildList {
            if (note.pinned) add("★")
            add(formatRelative(note.createdAt))
            add(note.language.uppercase())
            add("${note.wordCount}p")
            if (note.synced) add("✓")
        }.joinToString(" · ")

        return LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), dp(9), dp(12), dp(9))
            background = surface(
                BG_SURFACE,
                dp(16).toFloat(),
                if (note.pinned) SIGNAL_PIN else LINE_SUBTLE,
                maxOf(1, dp(1)),
            )
            addView(
                label(context, 10.5f, if (note.synced) SIGNAL_OK else INK_MUTED, mono = true).apply {
                    text = metaParts
                    gravity = Gravity.START
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                },
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT),
            )
            addView(
                label(context, 13.5f, INK_PRIMARY).apply {
                    text = note.text
                    gravity = Gravity.START
                    maxLines = 3
                    ellipsize = TextUtils.TruncateAt.END
                },
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(3) },
            )
            onTap {
                startActivity(
                    Intent(this@MainActivity, NoteDetailActivity::class.java)
                        .putExtra(NoteDetailActivity.EXTRA_NOTE_ID, note.id)
                )
            }
        }
    }
}
