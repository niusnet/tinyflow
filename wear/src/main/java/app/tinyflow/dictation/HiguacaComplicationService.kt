package app.tinyflow.dictation

import android.app.PendingIntent
import android.content.Intent
import android.graphics.drawable.Icon
import androidx.wear.watchface.complications.data.ComplicationData
import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.MonochromaticImage
import androidx.wear.watchface.complications.data.MonochromaticImageComplicationData
import androidx.wear.watchface.complications.data.PlainComplicationText
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.data.SmallImage
import androidx.wear.watchface.complications.data.SmallImageComplicationData
import androidx.wear.watchface.complications.data.SmallImageType
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationRequest

/**
 * Watch Face Complication: launches Higuaca straight into live voice recording from any watch face.
 */
class HiguacaComplicationService : ComplicationDataSourceService() {

    private fun tapIntent(): PendingIntent {
        val intent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
            putExtra(MainActivity.EXTRA_AUTO_START, true)
        }
        return PendingIntent.getActivity(
            this,
            901,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun buildData(type: ComplicationType, preview: Boolean): ComplicationData? {
        val count = if (preview) 3 else NotesStore.load(this).size
        val desc = PlainComplicationText.Builder("Dictar con Higuaca").build()
        val micIcon = Icon.createWithResource(this, R.drawable.ic_mic)
        val monoImage = MonochromaticImage.Builder(micIcon).build()
        val action = if (preview) null else tapIntent()

        return when (type) {
            ComplicationType.SHORT_TEXT -> ShortTextComplicationData.Builder(
                PlainComplicationText.Builder(if (count > 0) "$count" else "Voz").build(),
                desc,
            )
                .setTitle(PlainComplicationText.Builder("Voz").build())
                .setMonochromaticImage(monoImage)
                .setTapAction(action)
                .build()

            ComplicationType.MONOCHROMATIC_IMAGE -> MonochromaticImageComplicationData.Builder(
                monoImage,
                desc,
            )
                .setTapAction(action)
                .build()

            ComplicationType.SMALL_IMAGE -> SmallImageComplicationData.Builder(
                SmallImage.Builder(micIcon, SmallImageType.ICON).build(),
                desc,
            )
                .setTapAction(action)
                .build()

            else -> null
        }
    }

    override fun getPreviewData(type: ComplicationType): ComplicationData? = buildData(type, true)

    override fun onComplicationRequest(
        request: ComplicationRequest,
        listener: ComplicationRequestListener,
    ) {
        listener.onComplicationData(buildData(request.complicationType, false))
    }
}
