package com.kbve.geoatlas

import android.Manifest.permission.ACCESS_COARSE_LOCATION
import android.Manifest.permission.ACCESS_FINE_LOCATION
import android.Manifest.permission.POST_NOTIFICATIONS
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.media.projection.MediaProjectionManager
import android.os.Build
import org.godotengine.godot.Godot
import org.godotengine.godot.plugin.GodotPlugin
import org.godotengine.godot.plugin.UsedByGodot

/** What Godot can ask of Android. */
class GeoAtlasDroid(godot: Godot) : GodotPlugin(godot) {
    override fun getPluginName() = "GeoAtlasDroid"

    /** Asks for location, and for notices, the first time; then counts miles. */
    @UsedByGodot
    fun startShift() = onUi { activity ->
        val wanted = buildList {
            add(ACCESS_FINE_LOCATION)
            add(ACCESS_COARSE_LOCATION)
            if (Build.VERSION.SDK_INT >= 33) add(POST_NOTIFICATIONS)
        }.filter { activity.checkSelfPermission(it) != PERMISSION_GRANTED }
        if (wanted.isEmpty()) begin(activity) else activity.requestPermissions(wanted.toTypedArray(), ASK_PLACE)
    }

    @UsedByGodot
    fun stopShift() = onUi { it.stopService(Intent(it, ShiftService::class.java)) }

    /** Android's own dialog, where the driver picks the one app to share. */
    @UsedByGodot
    fun shareScreen() = onUi { activity ->
        val manager = activity.getSystemService(MediaProjectionManager::class.java)
        @Suppress("DEPRECATION")
        activity.startActivityForResult(manager.createScreenCaptureIntent(), ASK_SCREEN)
    }

    @UsedByGodot
    fun stopSharing() = onUi { it.startService(ShiftService.intent(it, ShiftService.CAPTURE_END)) }

    @UsedByGodot
    fun isSharing() = ShiftService.capturing

    @UsedByGodot
    fun hasLocation() = activity?.checkSelfPermission(ACCESS_FINE_LOCATION) == PERMISSION_GRANTED

    override fun onMainResume() {
        ShiftService.inFront = true
    }

    override fun onMainPause() {
        ShiftService.inFront = false
    }

    override fun onMainRequestPermissionsResult(code: Int, permissions: Array<String>, results: IntArray) {
        if (code == ASK_PLACE) activity?.let(::begin)
    }

    override fun onMainActivityResult(code: Int, result: Int, data: Intent?) {
        val activity = activity ?: return
        if (code != ASK_SCREEN || result != Activity.RESULT_OK || data == null) return
        activity.startForegroundService(
            ShiftService.intent(activity, ShiftService.CAPTURE)
                .putExtra(ShiftService.RESULT, result)
                .putExtra(ShiftService.CONSENT, data),
        )
    }

    private fun begin(activity: Activity) {
        if (hasLocation()) activity.startForegroundService(ShiftService.intent(activity, ShiftService.SHIFT))
    }

    private fun onUi(what: (Activity) -> Unit) {
        val activity = activity ?: return
        activity.runOnUiThread { what(activity) }
    }

    private companion object {
        const val ASK_PLACE = 7301
        const val ASK_SCREEN = 7302
    }
}
