package app.tinyflow.dictation

import android.Manifest
import android.animation.ValueAnimator
import android.app.*
import android.content.*
import android.content.res.Configuration
import android.graphics.*
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.*
import android.provider.Settings
import android.view.*
import android.view.animation.PathInterpolator
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import kotlin.math.abs
import kotlin.math.roundToInt

/** Only a visible activity may arm the microphone foreground service. */
fun MainActivity.controlPill(action: String): String {
    val intent = Intent(this, GlobalPillService::class.java)
    if (action == "disable") {
        stopService(intent)
        return "off"
    }
    if (!Settings.canDrawOverlays(this)) {
        if (action == "enable") {
            val permission = Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName"))
            startActivity(permission)
        }
        return "overlay"
    }
    if (!canRecord()) {
        if (action == "enable") {
            if (Build.VERSION.SDK_INT >= 33) requestMicrophone(Manifest.permission.POST_NOTIFICATIONS) else requestMicrophone()
        }
        return "microphone"
    }
    if (GlobalPillService.visible) return "on"
    if (action == "enable") {
        startForegroundService(intent)
        return "starting"
    }
    return "off"
}

class GlobalPillService : Service(), DictationRecorder.Listener {
    companion object {
        private const val CHANNEL = "dictation"
        private const val NOTIFICATION = 42
        @Volatile var visible = false
            private set
    }

    private val main = Handler(Looper.getMainLooper())
    private val windows by lazy { requireNotNull(getSystemService(WindowManager::class.java)) }
    private val notifications by lazy { requireNotNull(getSystemService(NotificationManager::class.java)) }
    private lateinit var pill: LinearLayout
    private lateinit var action: TextView
    private lateinit var close: TextView
    private lateinit var wave: Wave
    private val params = WindowManager.LayoutParams(
        WindowManager.LayoutParams.WRAP_CONTENT, WindowManager.LayoutParams.WRAP_CONTENT,
        WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
        PixelFormat.TRANSLUCENT
    )
    private val recorder by lazy { DictationRecorder(this, "overlay", this) }
    private var compact = false
    private var resize: ValueAnimator? = null
    private var snap: ValueAnimator? = null
    private val position by lazy { getSharedPreferences("pill_position", Context.MODE_PRIVATE) }
    private val maxY: Int get() = (resources.displayMetrics.heightPixels - dp(56)).coerceAtLeast(0)
    private var dockRight = true
    private val resetLabel = Runnable { action.text = "Dictar" }
    private val screenOff = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) { stopSelf() }
    }

    private fun dp(value: Int) = (value * resources.displayMetrics.density).roundToInt()

    override fun onBind(intent: Intent?) = null

    override fun onCreate() {
        super.onCreate()
        notifications.createNotificationChannel(NotificationChannel(CHANNEL, "Dictado global", NotificationManager.IMPORTANCE_LOW))
        registerReceiver(screenOff, IntentFilter(Intent.ACTION_SCREEN_OFF))
    }

    private fun notification(recording: Boolean): Notification {
        val stop = PendingIntent.getService(this, 0, Intent(this, GlobalPillService::class.java).setAction("close"), PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_btn_speak_now)
            .setContentTitle(if (recording) "TinyFlow · Escuchando" else "TinyFlow · Pastilla global")
            .setContentText(if (recording) "Toca Finalizar para transcribir" else "Micrófono apagado")
            .setOngoing(true).setOnlyAlertOnce(true)
            .addAction(Notification.Action.Builder(null, "Cerrar pastilla", stop).build())
            .build()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == "close" || !Settings.canDrawOverlays(this)) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (!visible) {
            try {
                startForeground(NOTIFICATION, notification(false))
                showPill()
                visible = true
            } catch (e: RuntimeException) {
                Toast.makeText(this, "No se pudo mostrar la pastilla. Revisa los permisos de TinyFlow.", Toast.LENGTH_LONG).show()
                stopSelf()
            }
        }
        return START_NOT_STICKY
    }

    private fun showPill() {
        pill = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(4), dp(4), dp(4), dp(4))
            background = GradientDrawable(GradientDrawable.Orientation.LEFT_RIGHT,
                intArrayOf(Color.rgb(54, 35, 31), Color.rgb(26, 26, 29))).apply {
                cornerRadius = dp(30).toFloat()
                setStroke(dp(1), 0x38ffffff)
            }
        }
        wave = Wave(this)
        wave.setOnClickListener { if (!recorder.recording && !recorder.processing) toggleCompact() }
        val slop = ViewConfiguration.get(this).scaledTouchSlop
        var dragging = false
        var ignoreGesture = false
        var initialX = 0f
        var initialY = 0f
        wave.setOnTouchListener { view, event ->
            if (event.actionMasked == MotionEvent.ACTION_DOWN) ignoreGesture = resize?.isRunning == true
            if (ignoreGesture) return@setOnTouchListener true
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    snap?.cancel()
                    dragging = false
                    initialX = event.rawX - params.x
                    initialY = event.rawY - params.y
                }
                MotionEvent.ACTION_MOVE -> {
                    val x = (event.rawX - initialX).roundToInt()
                    val y = (event.rawY - initialY).roundToInt()
                    if (!dragging && abs(x - params.x) < slop && abs(y - params.y) < slop) return@setOnTouchListener true
                    dragging = true
                    params.x = x
                    params.y = y
                    reposition()
                }
                MotionEvent.ACTION_UP -> {
                    if (dragging) {
                        dockRight = params.x * 2 + pill.width >= resources.displayMetrics.widthPixels
                        position.edit()
                            .putBoolean("right", dockRight)
                            .putFloat("heightFraction", params.y.toFloat() / maxY.coerceAtLeast(1))
                            .apply()
                        view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                        snapToEdge()
                    } else {
                        view.performClick()
                        if (recorder.recording || recorder.processing) snapToEdge()
                    }
                }
                MotionEvent.ACTION_CANCEL -> snapToEdge()
            }
            true
        }
        action = TextView(this).apply {
            gravity = Gravity.CENTER
            text = "Dictar"
            textSize = 15f
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(CORAL)
            setOnClickListener {
                if (!recorder.recording) startCapture() else {
                    recorder.stop(false)
                    it.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                }
            }
        }
        close = TextView(this).apply {
            text = "×"
            textSize = 22f
            gravity = Gravity.CENTER
            contentDescription = "Cerrar pastilla"
            setTextColor(Color.WHITE)
            background = GradientDrawable().apply { shape = GradientDrawable.OVAL; setColor(0x14ffffff) }
            setOnClickListener {
                if (recorder.recording) recorder.stop(true) else stopSelf()
                it.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
            }
        }
        pill.addView(wave, dp(48), dp(48))
        pill.addView(action, dp(104), dp(48))
        pill.addView(close, dp(48), dp(48))
        params.gravity = Gravity.TOP or Gravity.LEFT
        restorePosition()
        windows.addView(pill, params)
        pill.alpha = 0f
        pill.scaleX = .92f
        pill.scaleY = .92f
        pill.animate().alpha(1f).scaleX(1f).scaleY(1f).setDuration(200).start()
    }

    private fun restorePosition() {
        compact = position.getBoolean("compact", false)
        params.width = if (compact) dp(56) else dp(208)
        wave.contentDescription = if (compact) "Expandir pastilla" else "Compactar pastilla"
        setExpansion(if (compact) 0f else 1f)
        dockRight = position.getBoolean("right", true)
        params.x = edgeX(params.width)
        val fraction = position.getFloat("heightFraction", -1f)
        params.y = if (fraction in 0f..1f) (maxY * fraction).roundToInt()
            else minOf(resources.displayMetrics.heightPixels / 3, maxY)
    }

    private fun edgeX(width: Int): Int {
        val room = (resources.displayMetrics.widthPixels - width).coerceAtLeast(0)
        val margin = minOf(dp(12), room / 2)
        return if (dockRight) room - margin else margin
    }

    private fun snapToEdge() {
        snap?.cancel()
        val target = edgeX(pill.width)
        if (target == params.x) return
        snap = ValueAnimator.ofInt(params.x, target).apply {
            duration = 220
            interpolator = PathInterpolator(.2f, 0f, 0f, 1f)
            addUpdateListener {
                params.x = it.animatedValue as Int
                if (pill.isAttachedToWindow) windows.updateViewLayout(pill, params)
            }
            start()
        }
    }

    private fun setExpansion(progress: Float) {
        action.alpha = ((progress - .4f) / .6f).coerceIn(0f, 1f)
        close.alpha = progress
        val visibility = if (progress == 0f) View.INVISIBLE else View.VISIBLE
        action.visibility = visibility
        close.visibility = visibility
    }

    private fun toggleCompact() {
        if (resize?.isRunning == true) return
        snap?.cancel()
        wave.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
        compact = !compact
        position.edit().putBoolean("compact", compact).apply()
        wave.contentDescription = if (compact) "Expandir pastilla" else "Compactar pastilla"
        val startWidth = pill.width
        val endWidth = if (compact) dp(56) else dp(208)
        val startX = params.x
        val endX = edgeX(endWidth)
        resize = ValueAnimator.ofInt(startWidth, endWidth).apply {
            duration = 240
            interpolator = PathInterpolator(.2f, 0f, 0f, 1f)
            addUpdateListener {
                params.width = it.animatedValue as Int
                setExpansion(if (compact) 1f - it.animatedFraction else it.animatedFraction)
                params.x = startX + ((endX - startX) * it.animatedFraction).roundToInt()
                if (pill.isAttachedToWindow) windows.updateViewLayout(pill, params)
            }
            start()
        }
    }

    private fun reposition() {
        val metrics = resources.displayMetrics
        val width = if (params.width > 0) params.width else pill.width
        params.x = params.x.coerceIn(0, (metrics.widthPixels - width).coerceAtLeast(0))
        params.y = params.y.coerceIn(0, maxY)
        if (pill.isAttachedToWindow) windows.updateViewLayout(pill, params)
    }

    override fun onConfigurationChanged(config: Configuration) {
        super.onConfigurationChanged(config)
        if (!visible) return
        snap?.cancel()
        if (resize?.isRunning == true) resize?.end()
        restorePosition()
        reposition()
    }

    private fun startCapture() {
        if (recorder.processing || compact || resize?.isRunning == true || !visible) return
        main.removeCallbacks(resetLabel)
        action.text = "Dictar"
        if (!Settings.canDrawOverlays(this) || !pill.isShown) { stopSelf(); return }
        val error = recorder.start()
        if (error != null) {
            Toast.makeText(this, error, Toast.LENGTH_LONG).show()
            return
        }
        action.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
        action.text = "Finalizar"
        wave.contentDescription = "Mover pastilla"
        close.contentDescription = "Cancelar dictado"
        notifications.notify(NOTIFICATION, notification(true))
    }

    override fun onLevel(level: Float) {
        if (!pill.isShown || !Settings.canDrawOverlays(this)) stopSelf() else wave.update(level)
    }

    private fun microphoneOff() {
        wave.update(0f)
        notifications.notify(NOTIFICATION, notification(false))
    }

    override fun onStopped(cancel: Boolean) {
        microphoneOff()
        action.isEnabled = false
        action.text = if (cancel) "Cancelando" else "Procesando"
        close.contentDescription = "Cerrar pastilla"
    }

    override fun onResult(state: String, text: String) {
        if (!visible || !pill.isAttachedToWindow) return
        microphoneOff()
        if (!recorder.processing) wave.contentDescription = "Compactar pastilla"
        action.isEnabled = !recorder.processing
        action.text = if (recorder.processing) "Procesando" else "Dictar"
        close.contentDescription = "Cerrar pastilla"
        if (state == "done" && text.isNotBlank()) {
            val clip = ClipData.newPlainText("TinyFlow", text)
            if (Build.VERSION.SDK_INT >= 33) {
                clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
            }
            try {
                requireNotNull(getSystemService(ClipboardManager::class.java)).setPrimaryClip(clip)
                action.text = "Copiado ✓"
                main.postDelayed(resetLabel, 1800)
            } catch (e: SecurityException) {
                Toast.makeText(this, "Abre el historial de TinyFlow para copiar el dictado", Toast.LENGTH_LONG).show()
            }
        } else if (state == "error" || state == "idle") {
            Toast.makeText(this, text, Toast.LENGTH_SHORT).show()
        }
    }

    override fun onDestroy() {
        visible = false
        snap?.cancel()
        resize?.cancel()
        unregisterReceiver(screenOff)
        recorder.close()
        main.removeCallbacksAndMessages(null)
        if (::pill.isInitialized && pill.isAttachedToWindow) windows.removeViewImmediate(pill)
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }
}
