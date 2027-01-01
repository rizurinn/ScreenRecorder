package dev.rizurinn.rustcorder

import android.app.AlertDialog
import android.os.Bundle
import android.text.Editable
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.widget.BaseAdapter
import android.widget.EditText
import android.widget.Switch
import android.widget.TextView
import dev.rizurinn.rustcorder.service.ScreenRecordService
import dev.rizurinn.rustcorder.service.ScreenRecordService.State

/** Video and audio settings. Locked while a recording is running. */
class SettingsActivity : RecordActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.settings_page)
        findViewById<View>(R.id.back).setOnClickListener { finish() }
        setUpResolution()
        setUpFps()
        setUpCodec()
        setUpAudio()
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
        val value = findViewById<TextView>(R.id.codec_value)
        value.text = settings.codec
        findViewById<View>(R.id.codec_row).setOnClickListener {
            val dialog = AlertDialog.Builder(this)
                .setTitle("Video encoding")
                .setAdapter(codecAdapter(), null)
                .setNegativeButton("Cancel", null)
                .show()
            // Set here because a listener given to the builder would also close the dialog.
            dialog.listView.setOnItemClickListener { _, _, position, _ ->
                val codec = CODECS[position]
                if (codec.encode == "—") return@setOnItemClickListener
                settings.codec = codec.name
                saveSettings()
                value.text = codec.name
                dialog.dismiss()
            }
        }
    }

    private fun codecAdapter() = object : BaseAdapter() {
        override fun getCount() = CODECS.size
        override fun getItem(position: Int) = CODECS[position]
        override fun getItemId(position: Int) = position.toLong()
        override fun areAllItemsEnabled() = false
        override fun isEnabled(position: Int) = CODECS[position].encode != "—"

        override fun getView(position: Int, reused: View?, parent: ViewGroup): View {
            val view = reused ?: layoutInflater.inflate(R.layout.codec, parent, false)
            val codec = CODECS[position]
            view.findViewById<TextView>(R.id.name).text = codec.name
            view.findViewById<TextView>(R.id.info).text =
                "Decode: ${codec.decode} · Encode: ${codec.encode}\n${codec.description}"
            view.alpha = if (isEnabled(position)) 1f else 0.4f
            return view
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
        val idle = ScreenRecordService.state == State.IDLE
        val panel = findViewById<View>(R.id.settings)
        if (panel.isEnabled != idle) setEnabled(panel, idle)
        panel.alpha = if (idle) 1f else 0.6f
        findViewById<View>(R.id.locked).visibility = if (idle) View.GONE else View.VISIBLE
    }
}
