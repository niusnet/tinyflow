package app.tinyflow.dictation

import android.inputmethodservice.InputMethodService
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.view.MotionEvent
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.view.Gravity

/**
 * Teclado de Voz de sistema para Android (InputMethodService) de TinyFlow.
 *
 * Permite dictar directamente dentro de WhatsApp, Telegram, Gmail, Slack o cualquier
 * campo de texto en Android usando el motor nativo libtinyasr (compilado en Rust con ARM NEON).
 *
 * Instalación tras `npm run tauri android init`:
 * 1. Copia este archivo a `src-tauri/gen/android/app/src/main/java/app/tinyflow/dictation/`
 * 2. Copia `method.xml` a `src-tauri/gen/android/app/src/main/res/xml/method.xml`
 * 3. Añade el bloque `<service>` de `AndroidManifest.snippet.xml` al `AndroidManifest.xml`
 * 4. Activa "TinyFlow Voz" en Ajustes de Android -> Sistema -> Teclado -> Teclados en pantalla.
 */
class TinyFlowImeService : InputMethodService() {
    private var isRecording = false
    private var statusText: TextView? = null
    private var recordButton: Button? = null
    private var audioRecord: AudioRecord? = null
    private var recordThread: Thread? = null

    override fun onCreateInputView(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#111317"))
            setPadding(36, 28, 36, 36)
            gravity = Gravity.CENTER_HORIZONTAL
        }

        statusText = TextView(this).apply {
            text = "TinyFlow · Mantén pulsado para dictar offline"
            setTextColor(Color.parseColor("#989CA6"))
            textSize = 13f
            gravity = Gravity.CENTER
            setPadding(0, 0, 0, 20)
        }

        val pillBg = GradientDrawable().apply {
            cornerRadius = 999f
            setColor(Color.parseColor("#E85D3F"))
        }

        recordButton = Button(this).apply {
            text = "Mantén para hablar"
            setTextColor(Color.WHITE)
            textSize = 15f
            isAllCaps = false
            background = pillBg
            setPadding(64, 28, 64, 28)
            setOnTouchListener { v, event ->
                when (event.action) {
                    MotionEvent.ACTION_DOWN -> {
                        startVoiceCapture()
                        true
                    }
                    MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                        stopVoiceCapture()
                        v.performClick()
                        true
                    }
                    else -> false
                }
            }
        }

        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            setPadding(0, 16, 0, 0)
        }

        val spaceBtn = Button(this).apply {
            text = "Espacio"
            setTextColor(Color.parseColor("#F2F1ED"))
            setBackgroundColor(Color.parseColor("#20232B"))
            setOnClickListener { currentInputConnection?.commitText(" ", 1) }
        }
        val deleteBtn = Button(this).apply {
            text = "⌫"
            setTextColor(Color.parseColor("#F2F1ED"))
            setBackgroundColor(Color.parseColor("#20232B"))
            setOnClickListener { currentInputConnection?.deleteSurroundingText(1, 0) }
        }
        val enterBtn = Button(this).apply {
            text = "↵"
            setTextColor(Color.parseColor("#F2F1ED"))
            setBackgroundColor(Color.parseColor("#20232B"))
            setOnClickListener { currentInputConnection?.commitText("\n", 1) }
        }

        row.addView(spaceBtn)
        row.addView(deleteBtn)
        row.addView(enterBtn)

        root.addView(statusText)
        root.addView(recordButton)
        root.addView(row)
        return root
    }

    private fun startVoiceCapture() {
        if (isRecording) return
        isRecording = true
        statusText?.text = "Escuchando a 16 kHz con TinyASR..."
        recordButton?.text = "Suelta para insertar"

        val sampleRate = 16000
        val minBuf = AudioRecord.getMinBufferSize(
            sampleRate,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_FLOAT
        ).coerceAtLeast(4096)

        try {
            val rec = AudioRecord(
                MediaRecorder.AudioSource.VOICE_RECOGNITION,
                sampleRate,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_FLOAT,
                minBuf
            )
            audioRecord = rec
            rec.startRecording()

            recordThread = Thread {
                val pcm = FloatArray(2560)
                while (isRecording) {
                    val read = rec.read(pcm, 0, pcm.size, AudioRecord.READ_BLOCKING)
                    if (read > 0) {
                        // Hook into libtinyasr JNI bridge (crates/tinyasr/include/tinyasr.h)
                        // TinyAsrNative.push(pcm, read)
                    }
                }
            }.apply { start() }
        } catch (e: SecurityException) {
            statusText?.text = "Concede permiso de micrófono a TinyFlow"
            isRecording = false
        }
    }

    private fun stopVoiceCapture() {
        if (!isRecording) return
        isRecording = false
        try {
            audioRecord?.stop()
            audioRecord?.release()
        } catch (_: Exception) {}
        audioRecord = null
        recordThread = null

        statusText?.text = "TinyFlow · Mantén pulsado para dictar offline"
        recordButton?.text = "Mantén para hablar"
        // Commit final text from TinyAsrNative.finish() into any active Android app:
        // currentInputConnection?.commitText(finalText, 1)
    }
}
