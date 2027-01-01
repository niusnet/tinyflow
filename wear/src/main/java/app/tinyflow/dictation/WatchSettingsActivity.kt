package app.tinyflow.dictation

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast

/**
 * Clean round-screen Watch Settings:
 * Language, auto-record on open, VAD silence auto-stop, filler cleanup, keyboard auto-send,
 * manual Bluetooth sync, and Wear OS keyboard setup.
 */
class WatchSettingsActivity : Activity() {

    private lateinit var list: LinearLayout

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val hPad = roundHorizontalPad()

        list = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(BG_WATCH)
            setPadding(hPad, dp(22), hPad, dp(48))
        }

        setContentView(
            ScrollView(this).apply {
                setBackgroundColor(BG_WATCH)
                isVerticalScrollBarEnabled = true
                addView(list)
                isFocusable = true
                isFocusableInTouchMode = true
                requestFocus()
            }
        )
        render()
    }

    private fun render() {
        list.removeAllViews()

        list.addView(
            label(this, 14f, INK_PRIMARY, bold = true).apply { text = "Ajustes · Higuaca" },
            LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = dp(10) },
        )

        addToggleRow(
            title = "Idioma",
            value = "${WatchPrefs.languageShort(this)} · ${WatchPrefs.languageName(this)}",
            active = true,
        ) {
            WatchPrefs.nextLanguage(this)
            refreshWatchSurfaces(this)
            render()
        }

        addToggleRow(
            title = "Auto-grabar al abrir",
            value = if (WatchPrefs.autoRecordOnOpen(this)) "Activado" else "Desactivado",
            active = WatchPrefs.autoRecordOnOpen(this),
        ) {
            WatchPrefs.setAutoRecordOnOpen(this, !WatchPrefs.autoRecordOnOpen(this))
            render()
        }

        addToggleRow(
            title = "Auto-parar al callar",
            value = WatchPrefs.autoStopLabel(this),
            active = WatchPrefs.autoStopSilenceMs(this) > 0,
        ) {
            WatchPrefs.cycleAutoStopSilenceMs(this)
            render()
        }

        addToggleRow(
            title = "Limpiar muletillas",
            value = if (WatchPrefs.cleanFillers(this)) "Activado" else "Desactivado",
            active = WatchPrefs.cleanFillers(this),
        ) {
            WatchPrefs.setCleanFillers(this, !WatchPrefs.cleanFillers(this))
            render()
        }

        addToggleRow(
            title = "Enviar auto en teclado",
            value = if (WatchPrefs.keyboardAutoSend(this)) "Activado" else "Desactivado",
            active = WatchPrefs.keyboardAutoSend(this),
        ) {
            WatchPrefs.setKeyboardAutoSend(this, !WatchPrefs.keyboardAutoSend(this))
            render()
        }

        val pendingCount = NotesStore.load(this).count { !it.synced }
        addToggleRow(
            title = "Sincronizar con teléfono",
            value = if (pendingCount > 0) "$pendingCount pendientes" else "Todo al día ✓",
            active = pendingCount == 0,
        ) {
            WatchSync.syncPending(this) { synced, left ->
                val msg = when {
                    synced > 0 -> "$synced notas enviadas ✓"
                    left > 0 -> "Conecta el teléfono por Bluetooth"
                    else -> "Todo ya sincronizado"
                }
                Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
                render()
            }
        }

        addToggleRow(
            title = "Teclado Higuaca Voz",
            value = "Abrir ajustes IME",
            active = false,
            accent = true,
        ) {
            runCatching { startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)) }.onFailure {
                Toast.makeText(this, "Abre Ajustes → Teclado en el reloj", Toast.LENGTH_LONG).show()
            }
        }
    }

    private fun addToggleRow(
        title: String,
        value: String,
        active: Boolean,
        accent: Boolean = false,
        onClick: () -> Unit,
    ) {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), dp(9), dp(12), dp(9))
            background = surface(
                if (accent) SIGNAL_REC_SOFT else BG_SURFACE,
                dp(16).toFloat(),
                LINE_SUBTLE,
                maxOf(1, dp(1)),
            )
            addView(
                label(context, 13f, if (accent) SIGNAL_REC else INK_PRIMARY, bold = true).apply {
                    text = title
                    gravity = Gravity.START
                },
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT),
            )
            addView(
                label(
                    context,
                    11.5f,
                    when {
                        accent -> INK_SECONDARY
                        active -> SIGNAL_OK
                        else -> INK_MUTED
                    },
                    mono = true,
                ).apply {
                    text = value
                    gravity = Gravity.START
                },
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(2) },
            )
            onTap(onClick)
        }
        list.addView(
            row,
            LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = dp(8) },
        )
    }
}
