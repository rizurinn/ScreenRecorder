package dev.rizurinn.rustcorder.ui

import android.app.AlertDialog
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.RadioButton
import android.widget.Switch
import android.widget.TextView
import dev.rizurinn.rustcorder.Core
import dev.rizurinn.rustcorder.R
import dev.rizurinn.rustcorder.RecordActivity
import dev.rizurinn.rustcorder.service.ScreenRecordService
import dev.rizurinn.rustcorder.service.ScreenRecordService.State

class QuickSettingsDialogActivity : RecordActivity() {

    private lateinit var dialog: AlertDialog
    private var resolution = 0

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        dialog = AlertDialog.Builder(this)
            .setView(R.layout.quick_dialog)
            .setPositiveButton("Start Recording", null)
            .setNegativeButton("Cancel") { _, _ -> finish() }
            .setOnCancelListener { finish() }
            .show()
        dialog.window?.apply {
            setBackgroundDrawableResource(R.drawable.dialog_sheet)
            setGravity(Gravity.BOTTOM)
            setLayout(WindowManager.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.WRAP_CONTENT)
            // The apps behind stay fully visible.
            clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND)
        }
        // Set here because a listener given to the builder would also close the dialog.
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener { startOrStop() }

        resolution = settings.width.takeIf { it == 1080 || it == 720 } ?: 480
        chips(R.id.res_1080 to 1080, R.id.res_720 to 720, R.id.res_480 to 480) { resolution = it }(resolution)
        chips(R.id.fps_30 to 30, R.id.fps_60 to 60) { settings.fps = it }(settings.fps)
        chips(
            R.id.audio_none to "None", R.id.audio_mic to "Mic",
            R.id.audio_internal to "Internal", R.id.audio_both to "Both",
        ) { settings.audio = it }(settings.audio)
        dialog.findViewById<Switch>(R.id.merge).apply {
            isChecked = settings.merge
            setOnCheckedChangeListener { _, checked -> settings.merge = checked }
        }
    }

    override fun findChip(id: Int): RadioButton = dialog.findViewById(id)

    override fun onDestroy() {
        dialog.dismiss()
        super.onDestroy()
    }

    override fun onRequestDone() = finish()

    private fun startOrStop() {
        if (ScreenRecordService.state != State.IDLE) {
            stopRecording()
            finish()
            return
        }
        settings.width = resolution
        settings.height = Core.presetHeight(resolution, Core.aspect(this))
        settings.bitrate = when (resolution) {
            1080 -> 8_000_000
            720 -> 4_000_000
            else -> 2_000_000
        }
        saveSettings()
        requestRecording()
    }

    override fun onStateChanged() {
        val idle = ScreenRecordService.state == State.IDLE
        val processing = ScreenRecordService.state == State.PROCESSING
        setEnabled(dialog.findViewById(R.id.settings), idle)
        dialog.findViewById<TextView>(R.id.locked).apply {
            visibility = if (idle) View.GONE else View.VISIBLE
            text = if (processing) "Saving and processing media…" else "Settings locked. Recording in progress…"
        }
        dialog.setCancelable(!processing)
        dialog.getButton(AlertDialog.BUTTON_NEGATIVE).isEnabled = !processing
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).apply {
            isEnabled = !processing
            text = if (idle) "Start Recording" else if (processing) "Finalizing…" else "Stop Recording"
            setTextColor(getColor(if (idle) R.color.primary else R.color.error))
        }
    }
}
