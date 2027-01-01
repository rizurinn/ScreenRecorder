package com.example

import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Bundle
import android.text.format.DateUtils
import android.view.View
import android.view.ViewGroup
import android.widget.BaseAdapter
import android.widget.Button
import android.widget.ListView
import android.widget.TextView
import android.widget.Toast
import androidx.core.content.FileProvider
import com.example.service.ScreenRecordService
import com.example.service.ScreenRecordService.State
import java.io.File
import java.text.DecimalFormat
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainActivity : RecordActivity() {

    private var recordings = emptyArray<Recording>()
    private lateinit var root: View
    private val tick = Runnable { showTime() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.main)
        root = findViewById(android.R.id.content)
        val list = findViewById<ListView>(R.id.list)
        // Phones show the record card in the list. Wide screens have it beside the history.
        if (findViewById<View>(R.id.badge) == null) {
            list.addHeaderView(layoutInflater.inflate(R.layout.header, list, false), null, false)
        }
        list.adapter = history

        findViewById<View>(R.id.start).setOnClickListener { requestRecording() }
        findViewById<View>(R.id.stop).setOnClickListener { stopRecording() }
        findViewById<View>(R.id.pause).setOnClickListener {
            val paused = ScreenRecordService.state == State.PAUSED
            send(if (paused) ScreenRecordService.ACTION_RESUME else ScreenRecordService.ACTION_PAUSE)
        }
        findViewById<View>(R.id.clear).setOnClickListener { delete(recordings) }
        findViewById<View>(R.id.open_settings).setOnClickListener {
            startActivity(Intent(this, SettingsActivity::class.java))
        }
        findViewById<View>(R.id.open_about).setOnClickListener {
            startActivity(Intent(this, AboutActivity::class.java))
        }
        findViewById<View>(R.id.summary).setOnClickListener {
            startActivity(Intent(this, SettingsActivity::class.java))
        }
    }

    override fun onStart() {
        reloadSettings()
        super.onStart()
    }

    override fun onStop() {
        root.removeCallbacks(tick)
        super.onStop()
    }

    private fun showSummary() {
        val audio = when (settings.audio) {
            "None" -> "Mute"
            "Mic" -> "Microphone"
            "Internal" -> "Device Audio"
            else -> "Mic & Device"
        }
        findViewById<TextView>(R.id.summary).text =
            "${settings.width}p · ${settings.fps} FPS · ${settings.codec} · $audio"
    }

    override fun onStateChanged() {
        refresh()
        val state = ScreenRecordService.state
        val idle = state == State.IDLE
        val processing = state == State.PROCESSING
        val recording = !idle && !processing
        val paused = state == State.PAUSED
        fun show(id: Int, visible: Boolean) {
            findViewById<View>(id).visibility = if (visible) View.VISIBLE else View.GONE
        }

        showSummary()
        show(R.id.badge, recording)
        show(R.id.controls, recording)
        show(R.id.ready_icon, idle)
        show(R.id.start, idle)
        show(R.id.progress, processing)
        show(R.id.summary, idle)

        val status = findViewById<TextView>(R.id.status)
        status.textSize = if (recording) 45f else 22f
        val detail = findViewById<TextView>(R.id.detail)
        root.removeCallbacks(tick)
        when {
            idle -> {
                status.text = "Ready to Record"
                detail.text = "Tap the button below to grant screen projection and start capturing. " +
                    "Adjust the settings to match your device for best performance."
            }
            processing -> {
                status.text = "Saving & Finalizing…"
                detail.text = "Don't close the app or start another recording. " +
                    "This takes longer when the phone was turned to landscape."
            }
            else -> {
                findViewById<TextView>(R.id.badge_text).text = if (paused) "PAUSED" else "REC"
                findViewById<Button>(R.id.pause).text = if (paused) "Resume" else "Pause"
                showTime()
            }
        }
    }

    /** Shows the recording time and, while recording, moves the pulse of the dot one step on. */
    private fun showTime() {
        findViewById<TextView>(R.id.status).text = DateUtils.formatElapsedTime(ScreenRecordService.elapsedMs() / 1000)
        findViewById<TextView>(R.id.detail).text = "${ScreenRecordService.video()} · ${settings.codec}"
        val dot = findViewById<View>(R.id.dot)
        if (ScreenRecordService.state == State.RECORDING) {
            dot.animate().alpha(if (dot.alpha < 0.7f) 1f else 0.4f).duration = 900
            root.postDelayed(tick, 1000 - ScreenRecordService.elapsedMs() % 1000)
        } else {
            dot.animate().alpha(1f)
        }
    }

    private fun refresh() {
        recordings = Core.history(Core.db(this))
        history.notifyDataSetChanged()
        findViewById<View>(R.id.empty).visibility = if (recordings.isEmpty()) View.VISIBLE else View.GONE
        findViewById<View>(R.id.clear).visibility = if (recordings.isEmpty()) View.GONE else View.VISIBLE
    }

    private fun delete(targets: Array<Recording>) {
        val db = Core.db(this)
        Thread {
            targets.forEach { Core.delete(db, it) }
            runOnUiThread { refresh() }
        }.start()
    }

    private val history = object : BaseAdapter() {
        private val date = SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.getDefault())
        private val number = DecimalFormat("#.##")

        override fun getCount() = recordings.size
        override fun getItem(position: Int) = recordings[position]
        override fun getItemId(position: Int) = recordings[position].id.toLong()
        override fun hasStableIds() = true

        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
            val view = convertView ?: layoutInflater.inflate(R.layout.recording, parent, false)
            val recording = recordings[position]
            val kb = recording.size / 1024.0
            val size = if (kb < 1024) "${number.format(kb)} KB" else "${number.format(kb / 1024)} MB"
            view.findViewById<TextView>(R.id.name).text = recording.name
            view.findViewById<TextView>(R.id.info).text = "${date.format(Date(recording.timestamp))} · $size"
            view.findViewById<TextView>(R.id.info_tech).text =
                "${recording.resolution} · ${recording.fps} FPS · ${recording.encoder}"
            view.findViewById<View>(R.id.play).setOnClickListener { open(recording, false) }
            view.findViewById<View>(R.id.share).setOnClickListener { open(recording, true) }
            view.findViewById<View>(R.id.delete).setOnClickListener { delete(arrayOf(recording)) }
            return view
        }
    }

    private fun open(recording: Recording, share: Boolean) {
        val file = File(recording.path)
        if (!file.exists()) {
            Toast.makeText(this, "Recorded source file expired or was deleted.", Toast.LENGTH_SHORT).show()
            return
        }
        val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", file)
        val type = if (file.extension == "wav") "audio/*" else "video/*"
        val intent = if (share) {
            Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)
        } else {
            Intent(Intent.ACTION_VIEW).setDataAndType(uri, type)
        }.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try {
            startActivity(if (share) Intent.createChooser(intent, "Share Screen Capture") else intent)
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, "No player found for this file.", Toast.LENGTH_LONG).show()
        }
    }
}
