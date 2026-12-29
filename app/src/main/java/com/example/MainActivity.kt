package com.example

import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Bundle
import android.text.Editable
import android.text.TextWatcher
import android.text.format.DateUtils
import android.view.View
import android.view.ViewGroup
import android.widget.AdapterView
import android.widget.BaseAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.ListView
import android.widget.Spinner
import android.widget.Switch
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
        // Phones show everything in one list. Wide screens have the settings beside it.
        if (findViewById<View>(R.id.settings) == null) {
            list.addHeaderView(layoutInflater.inflate(R.layout.header, list, false), null, false)
        }
        list.adapter = history

        setUpResolution()
        setUpFps()
        setUpCodec()
        setUpAudio()

        findViewById<View>(R.id.start).setOnClickListener { requestRecording() }
        findViewById<View>(R.id.stop).setOnClickListener { stopRecording() }
        findViewById<View>(R.id.pause).setOnClickListener {
            val paused = ScreenRecordService.state == State.PAUSED
            send(if (paused) ScreenRecordService.ACTION_RESUME else ScreenRecordService.ACTION_PAUSE)
        }
        findViewById<View>(R.id.clear).setOnClickListener { delete(recordings) }
    }

    override fun onStop() {
        root.removeCallbacks(tick)
        super.onStop()
    }

    private fun setUpResolution() {
        val aspect = Core.aspect(this)
        val width = findViewById<EditText>(R.id.width)
        val height = findViewById<EditText>(R.id.height)
        val custom = findViewById<View>(R.id.custom_resolution)
        val select = chips(R.id.res_1080 to 1080, R.id.res_720 to 720, R.id.res_480 to 480, R.id.res_custom to 0) {
            custom.visibility = if (it == 0) View.VISIBLE else View.GONE
            if (it != 0) {
                width.setText(it.toString())
                height.setText(Core.presetHeight(it, aspect).toString())
            }
        }
        val isPreset = settings.width in intArrayOf(1080, 720, 480) &&
            settings.height == Core.presetHeight(settings.width, aspect)
        select(if (isPreset) settings.width else 0)
        custom.visibility = if (isPreset) View.GONE else View.VISIBLE
        bind(width, settings.width) { settings.width = it ?: 1080 }
        bind(height, settings.height) { settings.height = it ?: 1920 }
    }

    private fun setUpFps() {
        val fps = findViewById<EditText>(R.id.fps)
        val custom = findViewById<View>(R.id.custom_fps)
        val select = chips(R.id.fps_60 to 60, R.id.fps_30 to 30, R.id.fps_24 to 24, R.id.fps_custom to 0) {
            custom.visibility = if (it == 0) View.VISIBLE else View.GONE
            if (it != 0) fps.setText(it.toString())
        }
        val isPreset = settings.fps in intArrayOf(60, 30, 24)
        select(if (isPreset) settings.fps else 0)
        custom.visibility = if (isPreset) View.GONE else View.VISIBLE
        bind(fps, settings.fps) { settings.fps = it ?: 30 }
    }

    private fun bind(field: EditText, value: Int, onChange: (Int?) -> Unit) {
        // The settings are the only saved state. Restoring old field text would overwrite them.
        field.isSaveEnabled = false
        field.setText(value.toString())
        field.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable) {
                onChange(s.toString().toIntOrNull())
                saveSettings()
            }
        })
    }

    private fun setUpCodec() {
        val spinner = findViewById<Spinner>(R.id.codec)
        spinner.isSaveEnabled = false
        spinner.adapter = object : BaseAdapter() {
            override fun getCount() = CODECS.size
            override fun getItem(position: Int) = CODECS[position]
            override fun getItemId(position: Int) = position.toLong()
            override fun areAllItemsEnabled() = false
            override fun isEnabled(position: Int) = CODECS[position].encode != "—"

            override fun getView(position: Int, convertView: View?, parent: ViewGroup) =
                row(position, convertView, parent, false)

            override fun getDropDownView(position: Int, convertView: View?, parent: ViewGroup) =
                row(position, convertView, parent, true)

            private fun row(position: Int, reused: View?, parent: ViewGroup, description: Boolean): View {
                val view = reused ?: layoutInflater.inflate(R.layout.codec, parent, false)
                val codec = CODECS[position]
                view.findViewById<TextView>(R.id.name).text = codec.name
                val support = "Decode: ${codec.decode} · Encode: ${codec.encode}"
                view.findViewById<TextView>(R.id.info).text =
                    if (description) "$support\n${codec.description}" else support
                view.alpha = if (isEnabled(position)) 1f else 0.4f
                return view
            }
        }
        spinner.setSelection(CODECS.indexOfFirst { it.name == settings.codec }.coerceAtLeast(0))
        spinner.onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
            override fun onItemSelected(parent: AdapterView<*>, view: View?, position: Int, id: Long) {
                if (CODECS[position].name == settings.codec) return
                settings.codec = CODECS[position].name
                saveSettings()
            }

            override fun onNothingSelected(parent: AdapterView<*>) {}
        }
    }

    private fun setUpAudio() {
        val header = findViewById<TextView>(R.id.audio_header)
        fun showIcon() = header.setCompoundDrawablesRelativeWithIntrinsicBounds(
            if (settings.audio == "None") R.drawable.ic_mute else R.drawable.ic_mic, 0, 0, 0
        )
        chips(
            R.id.audio_none to "None", R.id.audio_mic to "Mic",
            R.id.audio_internal to "Internal", R.id.audio_both to "Both",
        ) {
            settings.audio = it
            saveSettings()
            showIcon()
        }(settings.audio)
        showIcon()
        val merge = findViewById<Switch>(R.id.merge)
        merge.isSaveEnabled = false
        merge.isChecked = settings.merge
        merge.setOnCheckedChangeListener { _, checked ->
            settings.merge = checked
            saveSettings()
        }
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

        val panel = findViewById<View>(R.id.settings)
        if (panel.isEnabled != idle) setEnabled(panel, idle)
        panel.alpha = if (idle) 1f else 0.6f
        show(R.id.locked, !idle)
        show(R.id.badge, recording)
        show(R.id.controls, recording)
        show(R.id.ready_icon, idle)
        show(R.id.start, idle)
        show(R.id.progress, processing)

        val status = findViewById<TextView>(R.id.status)
        status.textSize = if (recording) 45f else 22f
        val detail = findViewById<TextView>(R.id.detail)
        root.removeCallbacks(tick)
        when {
            idle -> {
                status.text = "Ready to Record"
                detail.text = "Tap below to grant screen projection and start capturing. " +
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
            view.findViewById<TextView>(R.id.info).text = "${date.format(Date(recording.timestamp))} · $size · " +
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

    private class Codec(val name: String, val decode: String, val encode: String, val description: String)

    private companion object {
        /** The names are stored in the settings and known to the Rust library. */
        val CODECS = arrayOf(
            Codec("H.264 / AVC", "HW", "HW", "Highly compatible, hardware accelerated."),
            Codec("H.265 / HEVC", "HW", "HW", "Modern efficient format, smaller file."),
            Codec("VP9", "HW", "SW", "High compression, software encoded."),
            Codec("VP8", "SW", "SW", "WebM format target, lightweight."),
            Codec("AV1", "SW", "SW", "Next-gen compression, software based."),
            Codec("MPEG-4 Visual", "SW", "SW", "Legacy video standard, software."),
            Codec("H.263", "SW", "SW", "Vintage 3GP standard, software."),
            Codec("WMV", "SW", "—", "Windows Media Video decoder only."),
        )
    }
}
