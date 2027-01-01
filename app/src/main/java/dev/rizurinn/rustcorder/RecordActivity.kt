package dev.rizurinn.rustcorder

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.RadioButton
import android.widget.Toast
import dev.rizurinn.rustcorder.service.ScreenRecordService

/** Screen that shows the recording settings and can start a recording. */
abstract class RecordActivity : Activity() {

    protected lateinit var settings: Settings
    private val stateListener = Runnable { onStateChanged() }

    /** Called when the screen appears and on every change of [ScreenRecordService.state]. */
    protected abstract fun onStateChanged()

    /** The recording was started, or the user refused a permission. */
    protected open fun onRequestDone() {}

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        settings = Core.loadSettings(this)
    }

    override fun onStart() {
        super.onStart()
        ScreenRecordService.listeners += stateListener
        onStateChanged()
    }

    override fun onStop() {
        ScreenRecordService.listeners -= stateListener
        super.onStop()
    }

    protected fun saveSettings() = Core.saveSettings(Core.prefs(this), settings)

    /** Picks up settings changed on another screen. */
    protected fun reloadSettings() {
        settings = Core.loadSettings(this)
    }

    protected fun stopRecording() = send(ScreenRecordService.ACTION_STOP)

    protected fun send(action: String) {
        startService(Intent(this, ScreenRecordService::class.java).setAction(action))
    }

    protected fun requestRecording() {
        val missing = buildList {
            if (settings.audio != "None") add(Manifest.permission.RECORD_AUDIO)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) add(Manifest.permission.POST_NOTIFICATIONS)
        }.filter { !granted(it) }
        if (missing.isEmpty()) requestCapture() else requestPermissions(missing.toTypedArray(), REQUEST)
    }

    private fun granted(permission: String) = checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

    private fun requestCapture() {
        val manager = getSystemService(MediaProjectionManager::class.java)
        @Suppress("DEPRECATION")
        startActivityForResult(manager.createScreenCaptureIntent(), REQUEST)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<String>, results: IntArray) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || granted(Manifest.permission.POST_NOTIFICATIONS)) {
            requestCapture()
        } else {
            Toast.makeText(this, "Notification permission is required to start recording", Toast.LENGTH_LONG).show()
            onRequestDone()
        }
    }

    @Deprecated("The replacement needs androidx.activity")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (resultCode == RESULT_OK && data != null) {
            startForegroundService(
                Intent(this, ScreenRecordService::class.java)
                    .setAction(ScreenRecordService.ACTION_START)
                    .putExtra(ScreenRecordService.EXTRA_RESULT_DATA, data)
            )
        } else {
            Toast.makeText(this, "Screen Recording Permission Denied", Toast.LENGTH_SHORT).show()
        }
        onRequestDone()
    }

    /** Makes the buttons with these IDs exclusive. [onSelect] runs when the user picks one. */
    protected fun <T> chips(vararg options: Pair<Int, T>, onSelect: (T) -> Unit): (T?) -> Unit {
        val buttons = options.map { (id, value) -> findChip(id) to value }
        val select = { selected: T? -> buttons.forEach { (button, value) -> button.isChecked = value == selected } }
        buttons.forEach { (button, value) ->
            button.setOnClickListener {
                select(value)
                onSelect(value)
            }
        }
        return select
    }

    protected open fun findChip(id: Int): RadioButton = findViewById(id)

    protected fun setEnabled(view: View, enabled: Boolean) {
        view.isEnabled = enabled
        if (view is ViewGroup) for (i in 0 until view.childCount) setEnabled(view.getChildAt(i), enabled)
    }

    private companion object {
        const val REQUEST = 1
    }
}
