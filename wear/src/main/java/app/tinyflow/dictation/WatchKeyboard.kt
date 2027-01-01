package app.tinyflow.dictation

import android.content.Intent
import android.inputmethodservice.InputMethodService
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Upgraded Wear OS Voice Keyboard (Higuaca Voz):
 * - In-keyboard language toggle (ES / EN / PT / IT)
 * - Live streaming partial text while dictating
 * - Tap ⌫ to delete character, long-press ⌫ to delete last word
 * - Quick punctuation bar (. , ? ↵) + ABC keyboard switch
 * - Respects silence auto-stop, filler cleanup, and optional auto-send
 */
class WatchKeyboard : InputMethodService(), DictationRecorder.Listener {
    private var recorder: DictationRecorder? = null
    private var field = 0
    private var dictatedField = 0
    private var pending: String? = null
    private var partial: String = ""
    private var message: String? = null

    private lateinit var root: LinearLayout
    private lateinit var langPill: TextView
    private lateinit var status: TextView
    private lateinit var erase: TextView
    private lateinit var dictate: WatchRecordDial
    private lateinit var send: TextView
    private lateinit var bottomBar: LinearLayout

    private val app get() = application as WatchApp
    private val recording get() = recorder?.recording == true
    private val processing get() = recorder?.processing == true

    override fun onEvaluateFullscreenMode() = false

    override fun onCreateInputView(): View {
        langPill = label(this, 10.5f, INK_SECONDARY, bold = true, mono = true).apply {
            setPadding(dp(8), dp(2), dp(8), dp(2))
            background = surface(BG_SURFACE, dp(10).toFloat(), LINE_SUBTLE, maxOf(1, dp(1)))
            onTap {
                WatchPrefs.nextLanguage(this@WatchKeyboard)
                refreshWatchSurfaces(this@WatchKeyboard)
                render()
            }
        }

        status = label(this, 12.5f, INK_SECONDARY).apply {
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.START
            gravity = Gravity.CENTER_HORIZONTAL or Gravity.BOTTOM
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }

        erase = roundKey("⌫") {
            when {
                recording -> recorder?.stop(true)
                pending != null -> {
                    pending = null
                    message = null
                }
                else -> {
                    sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
                    message = null
                }
            }
            render()
        }.apply {
            setOnLongClickListener {
                if (!recording && pending == null) {
                    it.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                    deleteLastWord()
                    message = null
                    render()
                    true
                } else false
            }
        }

        dictate = WatchRecordDial(this).apply { onTap(::act) }

        send = roundKey("✓") {
            if (!sendDefaultEditorAction(true)) requestHideSelf(0)
        }.apply {
            contentDescription = "Aceptar"
        }

        val centerRow = LinearLayout(this).apply {
            gravity = Gravity.CENTER
            addView(erase, dp(44), dp(44))
            addView(
                dictate,
                LinearLayout.LayoutParams(dp(76), dp(76)).apply { setMargins(dp(8), 0, dp(8), 0) },
            )
            addView(send, dp(44), dp(44))
        }

        bottomBar = LinearLayout(this).apply {
            gravity = Gravity.CENTER
            addView(miniKey(".") { commitPunct(". ") })
            addView(miniKey(",") { commitPunct(", ") })
            addView(miniKey("?") { commitPunct("? ") })
            addView(miniKey("↵") { currentInputConnection?.commitText("\n", 1) })
            addView(
                miniKey("ABC", wide = true) {
                    if (!switchToPreviousInputMethod()) {
                        getSystemService(InputMethodManager::class.java)?.showInputMethodPicker()
                    }
                }.apply { contentDescription = "Cambiar teclado" }
            )
        }

        val topBox = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL or Gravity.BOTTOM
            addView(langPill, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(3)
            })
            addView(status, LinearLayout.LayoutParams(dp(144), LinearLayout.LayoutParams.WRAP_CONTENT))
        }

        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setBackgroundColor(BG_WATCH)
            minimumHeight = resources.displayMetrics.heightPixels
            addView(
                topBox,
                LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f).apply {
                    topMargin = dp(8)
                    bottomMargin = dp(4)
                },
            )
            addView(centerRow)
            addView(
                LinearLayout(context).apply {
                    gravity = Gravity.CENTER_HORIZONTAL or Gravity.TOP
                    addView(
                        bottomBar,
                        LinearLayout.LayoutParams(
                            LinearLayout.LayoutParams.WRAP_CONTENT,
                            LinearLayout.LayoutParams.WRAP_CONTENT,
                        ).apply { topMargin = dp(6) },
                    )
                },
                LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f),
            )
        }

        render()
        return root
    }

    private fun roundKey(text: String, action: () -> Unit) = label(this, 18f, INK_PRIMARY).apply {
        this.text = text
        background = surface(BG_ELEVATED, dp(22).toFloat(), LINE_SUBTLE, maxOf(1, dp(1)))
        onTap(action)
    }

    private fun miniKey(text: String, wide: Boolean = false, action: () -> Unit) =
        label(this, if (wide) 10.5f else 13f, INK_SECONDARY, bold = wide, mono = wide).apply {
            this.text = text
            background = surface(BG_SURFACE, dp(13).toFloat(), LINE_SUBTLE, maxOf(1, dp(1)))
            layoutParams = LinearLayout.LayoutParams(dp(if (wide) 40 else 28), dp(28)).apply {
                setMargins(dp(2), 0, dp(2), 0)
            }
            onTap(action)
        }

    private fun commitPunct(p: String) {
        currentInputConnection?.commitText(p, 1)
        render()
    }

    private fun deleteLastWord() {
        val ic = currentInputConnection ?: return
        val before = ic.getTextBeforeCursor(64, 0)?.toString() ?: return
        if (before.isEmpty()) return
        var i = before.length
        while (i > 0 && before[i - 1].isWhitespace()) i--
        while (i > 0 && !before[i - 1].isWhitespace()) i--
        val deleteCount = before.length - i
        if (deleteCount > 0) ic.deleteSurroundingText(deleteCount, 0)
    }

    override fun onStartInput(info: EditorInfo?, restarting: Boolean) {
        super.onStartInput(info, restarting)
        if (restarting) return
        field++
        recorder?.stop(false)
    }

    override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        if (!restarting && !processing) {
            message = null
            partial = ""
        }
        app.onModel += ::render
        render()
    }

    override fun onUpdateSelection(oldStart: Int, oldEnd: Int, newStart: Int, newEnd: Int, from: Int, to: Int) {
        super.onUpdateSelection(oldStart, oldEnd, newStart, newEnd, from, to)
        render()
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        super.onFinishInputView(finishingInput)
        app.onModel -= ::render
        recorder?.stop(false)
    }

    private fun act() {
        val text = pending
        when {
            recording -> recorder?.stop(false)
            text != null -> if (insert(text)) pending = null
            !canRecord() -> startActivity(
                Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
            else -> {
                dictatedField = field
                partial = ""
                val mode = WatchPrefs.engineMode(this, allowAutoStop = true)
                recorder = DictationRecorder(this, mode, this)
                message = recorder?.start()
            }
        }
        render()
    }

    private fun render() {
        if (!::root.isInitialized) return
        val model = app.modelState
        val idle = !recording && !processing
        val blocked = currentInputEditorInfo.isPassword()

        langPill.text = WatchPrefs.languageShort(this)
        langPill.visibility = if (idle) View.VISIBLE else View.INVISIBLE

        dictate.show(recording, recording || (idle && !blocked && model == ""))
        if (pending != null) dictate.contentDescription = "Insertar aquí"

        erase.text = if (recording || pending != null) "✕" else "⌫"
        erase.contentDescription = when {
            recording -> "Cancelar"
            pending != null -> "Descartar"
            else -> "Borrar (mantén para borrar palabra)"
        }
        send.visibility = if (idle) View.VISIBLE else View.INVISIBLE
        bottomBar.visibility = if (idle) View.VISIBLE else View.INVISIBLE
        erase.visibility = if (processing) View.INVISIBLE else View.VISIBLE

        status.setTextColor(INK_SECONDARY)
        status.text = when {
            recording && partial.isNotBlank() -> {
                status.setTextColor(INK_PRIMARY)
                partial
            }
            recording -> "Escuchando…"
            processing -> "Transcribiendo…"
            blocked -> "No disponible en contraseñas"
            model == null -> "Preparando modelo…"
            model != "" -> model
            pending != null -> "Toca para insertar: $pending"
            message != null -> message
            !canRecord() -> "Permite el micrófono"
            else -> currentInputConnection?.getTextBeforeCursor(200, 0)?.takeIf { it.isNotBlank() }
                ?.let {
                    status.setTextColor(INK_PRIMARY)
                    if (it.length > 36) "…${it.takeLast(36)}" else it
                } ?: "Toca para dictar"
        }
        root.keepScreenOn = recording
    }

    override fun onLevel(level: Float) = dictate.updateLevel(level)

    override fun onPartial(text: String) {
        partial = text
        render()
    }

    override fun onStopped(cancel: Boolean) {
        partial = ""
        render()
    }

    override fun onResult(state: String, text: String) {
        partial = ""
        message = text.takeIf { state != "done" }
        if (state == "done") {
            val inserted = field == dictatedField && isInputViewShown && insert(text)
            if (inserted) {
                if (WatchPrefs.keyboardAutoSend(this)) {
                    sendDefaultEditorAction(true)
                }
            } else {
                pending = text
            }
        }
        render()
    }

    private fun insert(text: String) = currentInputConnection?.insertDictation(text) ?: false

    override fun onDestroy() {
        recorder?.close()
        super.onDestroy()
    }
}
