package app.tinyflow.dictation

import android.content.Context
import android.os.Handler
import android.os.Looper
import com.google.android.gms.wearable.Wearable
import org.json.JSONObject

/**
 * Sends dictated watch notes to Higuaca on the paired Android phone over Bluetooth
 * using the Play Services Wearable MessageClient (path `/higuaca/note`).
 * Safe no-op if the watch is standalone / disconnected from a phone.
 */
object WatchSync {
    const val PATH_NOTE = "/higuaca/note"
    private val main = Handler(Looper.getMainLooper())

    fun sendNote(
        context: Context,
        note: WatchNote,
        onDone: ((ok: Boolean, message: String) -> Unit)? = null,
    ) {
        val appCtx = context.applicationContext
        val payload = JSONObject().apply {
            put("id", note.id)
            put("text", note.text)
            put("language", note.language)
            put("durationMs", note.durationSec * 1000L)
            put("createdAt", note.createdAt)
        }.toString().toByteArray(Charsets.UTF_8)

        runCatching {
            Wearable.getNodeClient(appCtx).connectedNodes
                .addOnSuccessListener { nodes ->
                    if (nodes.isEmpty()) {
                        main.post { onDone?.invoke(false, "Teléfono no conectado") }
                        return@addOnSuccessListener
                    }
                    val client = Wearable.getMessageClient(appCtx)
                    var remaining = nodes.size
                    var succeeded = false
                    for (node in nodes) {
                        client.sendMessage(node.id, PATH_NOTE, payload)
                            .addOnSuccessListener {
                                succeeded = true
                                NotesStore.markSynced(appCtx, note.id)
                            }
                            .addOnCompleteListener {
                                remaining--
                                if (remaining == 0) {
                                    main.post {
                                        onDone?.invoke(
                                            succeeded,
                                            if (succeeded) "Enviado al teléfono ✓" else "No se pudo sincronizar",
                                        )
                                    }
                                }
                            }
                    }
                }
                .addOnFailureListener {
                    main.post { onDone?.invoke(false, "Bluetooth/Wear no disponible") }
                }
        }.onFailure {
            main.post { onDone?.invoke(false, "Sincronización no disponible") }
        }
    }

    fun syncPending(
        context: Context,
        onDone: ((syncedCount: Int, pendingLeft: Int) -> Unit)? = null,
    ) {
        val appCtx = context.applicationContext
        val pending = NotesStore.load(appCtx).filter { !it.synced }
        if (pending.isEmpty()) {
            main.post { onDone?.invoke(0, 0) }
            return
        }
        var remaining = pending.size
        var syncedCount = 0
        for (note in pending) {
            sendNote(appCtx, note) { ok, _ ->
                if (ok) syncedCount++
                remaining--
                if (remaining == 0) {
                    main.post { onDone?.invoke(syncedCount, pending.size - syncedCount) }
                }
            }
        }
    }
}
