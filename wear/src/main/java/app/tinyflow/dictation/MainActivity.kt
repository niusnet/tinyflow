package app.tinyflow.dictation

import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.SystemClock
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import org.json.JSONArray

/** Dictates notes on the watch and keeps the latest ones. */
class MainActivity : Activity(), DictationRecorder.Listener {
    private var recorder: DictationRecorder? = null
    private var message: String? = null
    private var stoppedAt = 0L
    private var onPermission: (() -> Unit)? = null

    private lateinit var language: TextView
    private lateinit var dictate: DictateButton
    private lateinit var status: TextView
    private lateinit var cancel: TextView
    private lateinit var notes: LinearLayout

    private val app get() = application as WatchApp
    private val recording get() = recorder?.recording == true
    private val processing get() = recorder?.processing == true

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        language = label(this, 13f, CORAL).apply {
            background = surface(0, dp(24).toFloat())
            onTap { Language.next(this@MainActivity); render() }
        }
        dictate = DictateButton(this).apply { onTap(::act) }
        status = label(this, 14f, MUTED).apply {
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        cancel = label(this, 13f).apply {
            text = "Cancelar"
            background = surface(0, dp(24).toFloat())
            onTap { recorder?.stop(true) }
        }
        notes = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        // The first screen holds the controls. Notes start below it, at the edge of a round display.
        val controls = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            addView(language, dp(104), dp(40))
            addView(dictate, dp(84), dp(84))
            addView(status, LinearLayout.LayoutParams(dp(148), WRAP_CONTENT).apply { topMargin = dp(6) })
            addView(cancel, dp(104), dp(40))
        }
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(controls, MATCH_PARENT, resources.displayMetrics.heightPixels - dp(12))
            addView(notes, MATCH_PARENT, WRAP_CONTENT)
            setPadding(0, 0, 0, dp(48))
        }
        setContentView(ScrollView(this).apply {
            isVerticalScrollBarEnabled = true
            addView(content)
            // The crown scrolls the focused view.
            isFocusable = true
            isFocusableInTouchMode = true
            requestFocus()
        })
        showNotes()
    }

    override fun onStart() {
        super.onStart()
        app.onModel += ::render
        render()
    }

    override fun onStop() {
        super.onStop()
        app.onModel -= ::render
        // Android silences the microphone in the background. The text still reaches the notes.
        recorder?.stop(false)
    }

    fun requestPermissions(permissions: Array<String>, done: () -> Unit) {
        onPermission = done
        requestPermissions(permissions, 1)
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<String>, results: IntArray) {
        super.onRequestPermissionsResult(code, permissions, results)
        onPermission?.invoke()
        onPermission = null
        render()
    }

    private fun act() {
        when {
            recording -> recorder?.stop(false)
            !canRecord() -> requestMicrophone()
            else -> {
                recorder = DictationRecorder(this, Language.code(this), this)
                message = recorder?.start()
            }
        }
        render()
    }

    private fun render() {
        val model = app.modelState
        val idle = !recording && !processing
        dictate.show(recording, recording || (idle && model == ""))
        language.text = Language.name(this)
        language.contentDescription = "Idioma: ${language.text}. Toca para cambiar"
        language.visibility = if (idle) View.VISIBLE else View.INVISIBLE
        cancel.visibility = if (recording) View.VISIBLE else View.INVISIBLE
        status.text = when {
            recording -> "Escuchando…"
            processing -> "Transcribiendo…"
            model == null -> "Preparando el modelo…"
            model != "" -> model
            else -> message ?: "Toca para dictar"
        }
        if (recording) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }

    override fun onLevel(level: Float) = dictate.wave.update(level)

    override fun onStopped(cancel: Boolean) {
        stoppedAt = SystemClock.elapsedRealtime()
        render()
    }

    override fun onResult(state: String, text: String) {
        message = if (state == "done") "Guardado ✓ · ${(SystemClock.elapsedRealtime() - stoppedAt) / 1000} s" else text
        if (state == "done") {
            Notes.save(this, listOf(text) + Notes.load(this))
            showNotes()
        }
        render()
    }

    private fun showNotes() {
        notes.removeAllViews()
        fun add(view: View, margin: Int = 6) = notes.addView(view, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply {
            setMargins(dp(20), dp(margin), dp(20), 0)
        })
        val saved = Notes.load(this)
        saved.forEachIndexed { index, text ->
            add(label(this, 15f).apply {
                this.text = text
                gravity = Gravity.START or Gravity.CENTER_VERTICAL
                minHeight = dp(48)
                setPadding(dp(14), dp(10), dp(14), dp(10))
                background = surface(0xff1c1c20.toInt(), dp(20).toFloat())
                onTap { choose(index, text) }
            })
        }
        add(label(this, 14f, CORAL).apply {
            text = "Activar teclado de voz"
            minHeight = dp(48)
            background = surface(0xff2a1d19.toInt(), dp(24).toFloat())
            onTap {
                runCatching { startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)) }.onFailure {
                    Toast.makeText(context, "Abre Ajustes → Teclado en el reloj", Toast.LENGTH_LONG).show()
                }
            }
        }, 14)
    }

    private fun choose(index: Int, text: String) {
        AlertDialog.Builder(this).setItems(arrayOf("Copiar", "Eliminar")) { _, item ->
            if (item == 0) {
                getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText("Higuaca", text))
                Toast.makeText(this, "Copiado", Toast.LENGTH_SHORT).show()
            } else {
                Notes.save(this, Notes.load(this).filterIndexed { i, _ -> i != index })
                showNotes()
            }
        }.show()
    }
}

/** The latest notes, newest first. */
object Notes {
    private fun prefs(context: Context) = context.getSharedPreferences("notes", Context.MODE_PRIVATE)
    fun load(context: Context): List<String> {
        val items = JSONArray(prefs(context).getString("items", "[]"))
        return List(items.length(), items::getString)
    }
    fun save(context: Context, items: List<String>) =
        prefs(context).edit().putString("items", JSONArray(items.take(50)).toString()).apply()
}
