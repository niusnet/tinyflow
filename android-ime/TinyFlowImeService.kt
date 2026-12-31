package app.tinyflow.dictation

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.WindowInsets
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.roundToInt

/** Walks the user through enabling the keyboard, allowing the microphone and choosing it. */
fun MainActivity.controlKeyboard(action: String): String {
    val keyboards = requireNotNull(getSystemService(InputMethodManager::class.java))
    val state = when {
        keyboards.enabledInputMethodList.none { it.packageName == packageName } -> "disabled"
        !canRecord() -> "microphone"
        else -> "ready"
    }
    if (action == "open") when (state) {
        "disabled" -> startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))
        "microphone" -> requestMicrophone()
        else -> keyboards.showInputMethodPicker()
    }
    return state
}

/** System keyboard that types the dictation at the cursor, without the clipboard. */
class TinyFlowImeService : InputMethodService(), DictationRecorder.Listener {
    private val main = Handler(Looper.getMainLooper())
    private val recorder by lazy { DictationRecorder(this, "keyboard", this) }
    // Identifies the text field, so a late result never lands in another one.
    private var field = 0
    private var dictatedField = 0
    private var pending: String? = null
    private var message: String? = null

    private lateinit var root: LinearLayout
    private lateinit var status: TextView
    private lateinit var wave: Wave
    private lateinit var discard: TextView
    private lateinit var action: TextView

    private val repeatDelete = object : Runnable {
        override fun run() {
            sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
            main.postDelayed(this, 60)
        }
    }
    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) { recorder.stop(false) }
    }

    private fun dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

    override fun onCreate() {
        super.onCreate()
        registerReceiver(screenOff, IntentFilter(Intent.ACTION_SCREEN_OFF))
    }

    // Landscape must keep showing the app's own text field.
    override fun onEvaluateFullscreenMode() = false

    override fun onCreateInputView(): View {
        wave = Wave(this)
        status = TextView(this).apply {
            textSize = 14f
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            setTextColor(Color.rgb(200, 200, 205))
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        discard = key("×", "Cancelar dictado", 22f) {
            if (recorder.recording) recorder.stop(true) else {
                pending = null
                message = null
                render()
            }
        }
        val header = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            addView(wave, dp(48), dp(48))
            addView(status, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginStart = dp(8)
                marginEnd = dp(8)
            })
            addView(discard, dp(48), dp(48))
        }
        action = key("Dictar", null, 17f) { act() }.apply {
            setTypeface(typeface, Typeface.BOLD)
        }
        val keys = LinearLayout(this).apply { isBaselineAligned = false }
        fun add(view: View, weight: Float) = keys.addView(view,
            LinearLayout.LayoutParams(0, dp(48), weight).apply { marginStart = dp(3); marginEnd = dp(3) })
        add(key("ABC", "Volver al teclado anterior", 14f) { leave() }, 1.3f)
        add(key(",", "Coma") { type(",") }, 1f)
        add(key("Espacio", null, 14f) { type(" ") }, 3f)
        add(key(".", "Punto") { type(".") }, 1f)
        add(key("⌫", "Borrar") { sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL) }.apply {
            setOnLongClickListener { repeatDelete.run(); true }
            setOnTouchListener { _, event ->
                if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) {
                    main.removeCallbacks(repeatDelete)
                }
                false
            }
        }, 1.3f)
        add(key("↵", "Intro", 26f) { sendKeyChar('\n') }, 1.3f)

        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM,
                intArrayOf(Color.rgb(36, 27, 26), Color.rgb(17, 17, 20)))
            addView(header)
            addView(action, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(60)).apply {
                setMargins(dp(3), dp(8), dp(3), dp(12))
            })
            addView(keys)
            setPadding(dp(9), dp(8), dp(9), dp(10))
            // Android 15+ draws the keyboard behind the navigation bar.
            setOnApplyWindowInsetsListener { view, insets ->
                if (Build.VERSION.SDK_INT >= 30) {
                    val bars = insets.getInsets(WindowInsets.Type.navigationBars() or WindowInsets.Type.displayCutout())
                    view.setPadding(dp(9) + bars.left, dp(8), dp(9) + bars.right, dp(10) + bars.bottom)
                }
                insets
            }
        }
        render()
        return root
    }

    private fun key(label: String, description: String?, size: Float = 20f, onClick: () -> Unit) = TextView(this).apply {
        text = label
        contentDescription = description
        textSize = size
        gravity = Gravity.CENTER
        setTextColor(Color.WHITE)
        background = surface(0x14ffffff)
        setOnClickListener {
            it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
            onClick()
        }
    }

    private fun surface(color: Int): RippleDrawable {
        val shape = GradientDrawable().apply {
            cornerRadius = dp(30).toFloat()
            setColor(color)
        }
        return RippleDrawable(ColorStateList.valueOf(0x40ffffff), shape, null)
    }

    override fun onStartInput(info: EditorInfo?, restarting: Boolean) {
        super.onStartInput(info, restarting)
        if (restarting) return
        field++
        recorder.stop(false)
    }

    override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        if (!restarting && !recorder.processing) message = null
        render()
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        super.onFinishInputView(finishingInput)
        main.removeCallbacks(repeatDelete)
        recorder.stop(false)
    }

    private fun isPassword(): Boolean {
        val type = currentInputEditorInfo?.inputType ?: return false
        return when (type and (InputType.TYPE_MASK_CLASS or InputType.TYPE_MASK_VARIATION)) {
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
            InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD -> true
            else -> false
        }
    }

    private fun render() {
        if (!::root.isInitialized) return
        val idle = !recorder.recording && !recorder.processing
        val blocked = isPassword()
        action.text = when {
            recorder.recording -> "Finalizar"
            recorder.processing -> "Procesando…"
            pending != null -> "Insertar aquí"
            !canRecord() -> "Permitir micrófono"
            else -> "Dictar"
        }
        action.isEnabled = recorder.recording || (idle && !blocked)
        action.alpha = if (action.isEnabled) 1f else .5f
        action.background = surface(if (recorder.recording) Color.rgb(74, 42, 35) else CORAL)
        action.setTextColor(if (recorder.recording) CORAL else Color.rgb(41, 24, 18))
        discard.visibility = if (recorder.recording || (idle && pending != null)) View.VISIBLE else View.INVISIBLE
        discard.contentDescription = if (recorder.recording) "Cancelar dictado" else "Descartar texto"
        status.text = when {
            recorder.recording -> "Escuchando… Máximo 2 minutos"
            blocked -> "El dictado no está disponible en contraseñas"
            pending != null -> "Pendiente: «$pending»"
            else -> message ?: "El texto aparecerá en el cursor"
        }
        // A screen timeout would cut the dictation short.
        root.keepScreenOn = recorder.recording
        if (!recorder.recording) wave.update(0f)
    }

    private fun act() {
        val text = pending
        if (recorder.recording) {
            recorder.stop(false)
            return
        }
        if (text != null) {
            if (insert(text)) {
                pending = null
                message = "Insertado ✓"
            }
        } else if (!canRecord()) {
            startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            message = "En TinyFlow, abre Ajustes → Teclado de voz"
        } else {
            dictatedField = field
            message = recorder.start()
        }
        render()
    }

    override fun onLevel(level: Float) = wave.update(level)

    override fun onStopped(cancel: Boolean) {
        message = if (cancel) "Cancelando…" else "Transcribiendo…"
        render()
    }

    override fun onResult(state: String, text: String) {
        message = text
        if (state == "done") {
            if (text.isBlank()) message = null
            else if (field == dictatedField && isInputViewShown && insert(text)) message = "Insertado ✓"
            else pending = text
        }
        render()
    }

    private fun insert(text: String): Boolean {
        val connection = currentInputConnection ?: return false
        val before = connection.getTextBeforeCursor(1, 0)?.lastOrNull()
        val space = if (before == null || before.isWhitespace() || before in "([{¿¡\"'«“‘/@#-") "" else " "
        return connection.commitText(space + text, 1)
    }

    private fun type(text: String) {
        currentInputConnection?.commitText(text, 1)
    }

    private fun leave() {
        if (Build.VERSION.SDK_INT >= 28 && switchToPreviousInputMethod()) return
        getSystemService(InputMethodManager::class.java)?.showInputMethodPicker()
    }

    override fun onDestroy() {
        unregisterReceiver(screenOff)
        main.removeCallbacks(repeatDelete)
        recorder.close()
        super.onDestroy()
    }
}
