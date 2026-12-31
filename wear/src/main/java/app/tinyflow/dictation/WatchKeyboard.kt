package app.tinyflow.dictation

import android.content.Intent
import android.graphics.Color
import android.inputmethodservice.InputMethodService
import android.text.TextUtils
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.LinearLayout
import android.widget.TextView

/** Voice keyboard for replies on the watch. It fills the round display, as Wear OS keyboards do. */
class WatchKeyboard : InputMethodService(), DictationRecorder.Listener {
    private var recorder: DictationRecorder? = null
    // Identifies the text field, so a late result never lands in another one.
    private var field = 0
    private var dictatedField = 0
    private var pending: String? = null
    private var message: String? = null

    private lateinit var root: LinearLayout
    private lateinit var status: TextView
    private lateinit var erase: TextView
    private lateinit var dictate: DictateButton
    private lateinit var send: TextView
    private lateinit var leave: TextView

    private val app get() = application as WatchApp
    private val recording get() = recorder?.recording == true
    private val processing get() = recorder?.processing == true

    override fun onEvaluateFullscreenMode() = false

    override fun onCreateInputView(): View {
        status = label(this, 13f).apply {
            maxLines = 3
            ellipsize = TextUtils.TruncateAt.END
            gravity = Gravity.CENTER_HORIZONTAL or Gravity.BOTTOM
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        erase = key("⌫") {
            when {
                recording -> recorder?.stop(true)
                pending != null -> { pending = null; message = null }
                else -> { sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL); message = null }
            }
            render()
        }
        dictate = DictateButton(this).apply { onTap(::act) }
        send = key("✓") { if (!sendDefaultEditorAction(true)) requestHideSelf(0) }
        send.contentDescription = "Aceptar"
        leave = key("ABC") {
            if (!switchToPreviousInputMethod()) getSystemService(InputMethodManager::class.java)?.showInputMethodPicker()
        }
        leave.textSize = 13f
        leave.contentDescription = "Volver al teclado anterior"

        val row = LinearLayout(this).apply {
            gravity = Gravity.CENTER
            addView(erase, dp(48), dp(48))
            addView(dictate, LinearLayout.LayoutParams(dp(80), dp(80)).apply { setMargins(dp(8), 0, dp(8), 0) })
            addView(send, dp(48), dp(48))
        }
        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setBackgroundColor(Color.BLACK)
            minimumHeight = resources.displayMetrics.heightPixels
            addView(status, LinearLayout.LayoutParams(dp(132), 0, 1f).apply { topMargin = dp(12); bottomMargin = dp(4) })
            addView(row)
            addView(LinearLayout(context).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                addView(leave, LinearLayout.LayoutParams(dp(64), dp(44)).apply { topMargin = dp(4) })
            }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))
        }
        render()
        return root
    }

    private fun key(text: String, action: () -> Unit) = label(this, 20f).apply {
        this.text = text
        background = surface(0xff232327.toInt(), dp(24).toFloat())
        onTap(action)
    }

    override fun onStartInput(info: EditorInfo?, restarting: Boolean) {
        super.onStartInput(info, restarting)
        if (restarting) return
        field++
        recorder?.stop(false)
    }

    override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        if (!restarting && !processing) message = null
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
            !canRecord() -> startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            else -> {
                dictatedField = field
                recorder = DictationRecorder(this, Language.code(this), this)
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
        dictate.show(recording, recording || (idle && !blocked && model == ""))
        if (pending != null) dictate.contentDescription = "Insertar aquí"
        erase.text = if (recording || pending != null) "✕" else "⌫"
        erase.contentDescription = when {
            recording -> "Cancelar dictado"
            pending != null -> "Descartar texto"
            else -> "Borrar"
        }
        for (key in listOf(send, leave)) key.visibility = if (idle) View.VISIBLE else View.INVISIBLE
        erase.visibility = if (processing) View.INVISIBLE else View.VISIBLE
        status.setTextColor(MUTED)
        status.text = when {
            recording -> "Escuchando…"
            processing -> "Transcribiendo…"
            blocked -> "No disponible en contraseñas"
            model == null -> "Preparando el modelo…"
            model != "" -> model
            pending != null -> "Toca para insertar: $pending"
            message != null -> message
            !canRecord() -> "Toca para permitir el micrófono"
            else -> currentInputConnection?.getTextBeforeCursor(200, 0)?.takeIf { it.isNotBlank() }
                ?.let { status.setTextColor(Color.WHITE); if (it.length > 36) "…${it.takeLast(36)}" else it } ?: "Toca para dictar"
        }
        root.keepScreenOn = recording
    }

    override fun onLevel(level: Float) = dictate.wave.update(level)

    override fun onStopped(cancel: Boolean) = render()

    override fun onResult(state: String, text: String) {
        message = text.takeIf { state != "done" }
        if (state == "done" && !(field == dictatedField && isInputViewShown && insert(text))) pending = text
        render()
    }

    private fun insert(text: String) = currentInputConnection?.insertDictation(text) ?: false

    override fun onDestroy() {
        recorder?.close()
        super.onDestroy()
    }
}
