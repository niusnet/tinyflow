package app.tinyflow.dictation

import androidx.annotation.Keep
import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.WearableListenerService
import org.json.JSONObject

/**
 * Receives dictated notes sent from Higuaca Wear OS over Bluetooth (`/higuaca/note`)
 * and persists them directly into the phone's Higuaca history via JNI.
 */
@Keep
class WatchSyncService : WearableListenerService() {

    private external fun saveWatchNote(
        dataDir: String,
        id: String,
        text: String,
        language: String,
        durationMs: Long,
    ): Boolean

    override fun onMessageReceived(messageEvent: MessageEvent) {
        if (messageEvent.path != "/higuaca/note") {
            super.onMessageReceived(messageEvent)
            return
        }
        runCatching {
            val json = JSONObject(String(messageEvent.data, Charsets.UTF_8))
            val id = json.optString("id", "").trim()
            val text = json.optString("text", "").trim()
            val lang = json.optString("language", "es").trim().ifEmpty { "es" }
            val durationMs = json.optLong("durationMs", 1000L).coerceAtLeast(1000L)
            if (text.isNotEmpty()) {
                System.loadLibrary("higuaca_lib")
                saveWatchNote(applicationContext.dataDir.absolutePath, id, text, lang, durationMs)
            }
        }
    }
}
