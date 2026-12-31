package com.kbve.geoatlas

import android.Manifest.permission.ACCESS_FINE_LOCATION
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION
import android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
import android.location.LocationListener
import android.location.LocationManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.util.Log
import java.util.TimeZone

/** Keeps a shift going while the driver is in another app and Godot is paused. */
class ShiftService : Service() {
    private lateinit var thread: HandlerThread
    private lateinit var handler: Handler
    private var listener: LocationListener? = null
    private var screen: ScreenReader? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        thread = HandlerThread("geoatlas-shift").apply { start() }
        handler = Handler(thread.looper)
        Core.open(filesDir.path)
        val notices = getSystemService(NotificationManager::class.java)
        notices.createNotificationChannel(
            NotificationChannel(SHIFT, "Shift running", NotificationManager.IMPORTANCE_LOW),
        )
        notices.createNotificationChannel(
            NotificationChannel(OFFER, "Offers", NotificationManager.IMPORTANCE_HIGH),
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            SHIFT -> if (located()) {
                foreground(FOREGROUND_SERVICE_TYPE_LOCATION)
                follow()
            } else {
                stopSelf()
            }
            CAPTURE -> capture(intent)
            CAPTURE_END -> screen?.stop()
            else -> stopSelf()
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        listener?.let { getSystemService(LocationManager::class.java).removeUpdates(it) }
        handler.post {
            screen?.stop()
            Core.flush()
            thread.quitSafely()
        }
        super.onDestroy()
    }

    private fun located() = checkSelfPermission(ACCESS_FINE_LOCATION) == PERMISSION_GRANTED

    private fun foreground(types: Int) {
        val title = if (types and FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION != 0) {
            "Reading offers from the app you shared"
        } else {
            "Counting miles"
        }
        startForeground(SHIFT_ID, notice(SHIFT, title, "Tap to open GeoAtlas").setOngoing(true).build(), types)
    }

    private fun notice(channel: String, title: String, text: String): Notification.Builder {
        val open = packageManager.getLaunchIntentForPackage(packageName)
        return Notification.Builder(this, channel)
            .setSmallIcon(android.R.drawable.ic_menu_compass)
            .setContentTitle(title)
            .setContentText(text)
            .setContentIntent(PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE))
    }

    @SuppressLint("MissingPermission")
    private fun follow() {
        if (listener != null) return
        val manager = getSystemService(LocationManager::class.java)
        if (LocationManager.GPS_PROVIDER !in manager.allProviders) return
        val heard = LocationListener { Core.fix(it.latitude, it.longitude, it.accuracy.toDouble(), it.time) }
        manager.requestLocationUpdates(LocationManager.GPS_PROVIDER, 2_000L, 5f, heard, thread.looper)
        listener = heard
    }

    private fun capture(intent: Intent) {
        val place = if (located()) FOREGROUND_SERVICE_TYPE_LOCATION else 0
        foreground(place or FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        if (place != 0) follow()
        val consent = if (Build.VERSION.SDK_INT >= 33) {
            intent.getParcelableExtra(CONSENT, Intent::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra(CONSENT)
        } ?: return
        val projection = getSystemService(MediaProjectionManager::class.java)
            .getMediaProjection(intent.getIntExtra(RESULT, 0), consent) ?: return
        handler.post {
            screen?.stop()
            screen = ScreenReader(this, projection, handler, { inFront }, ::heard, ::captureEnded).also { it.start() }
            capturing = true
        }
    }

    private fun heard(lines: Array<String>) {
        val now = System.currentTimeMillis()
        val told = Core.screen(lines, now, TimeZone.getDefault().getOffset(now) / 60_000) ?: return
        val notices = getSystemService(NotificationManager::class.java)
        if (told.isEmpty()) {
            notices.cancel(OFFER_ID)
            return
        }
        val notice = notice(OFFER, told[0], told[1])
            .setTimeoutAfter(OFFER_SHOWN_MS)
            .setCategory(Notification.CATEGORY_RECOMMENDATION)
            .build()
        notices.notify(OFFER_ID, notice)
    }

    private fun captureEnded() {
        capturing = false
        screen = null
        getSystemService(NotificationManager::class.java).cancel(OFFER_ID)
        if (located()) {
            try {
                foreground(FOREGROUND_SERVICE_TYPE_LOCATION)
            } catch (e: IllegalStateException) {
                Log.w("GeoAtlas", "the shift's notice still says it is reading", e)
            }
        } else {
            stopSelf()
        }
    }

    companion object {
        const val SHIFT = "shift"
        const val CAPTURE = "capture"
        const val CAPTURE_END = "capture_end"
        const val RESULT = "result"
        const val CONSENT = "consent"
        private const val OFFER = "offer"
        private const val SHIFT_ID = 1
        private const val OFFER_ID = 2
        private const val OFFER_SHOWN_MS = 45_000L

        @Volatile
        var capturing = false
            private set

        /** GeoAtlas is what the driver sees, so a shared screen shows only its own numbers. */
        @Volatile
        var inFront = false

        fun intent(context: Context, action: String): Intent =
            Intent(context, ShiftService::class.java).setAction(action)
    }
}
