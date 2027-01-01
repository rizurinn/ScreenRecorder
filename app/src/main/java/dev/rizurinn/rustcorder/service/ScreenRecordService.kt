package dev.rizurinn.rustcorder.service

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.MediaRecorder
import android.media.MediaScannerConnection
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.text.format.DateUtils
import android.util.Log
import android.view.Display
import android.widget.Toast
import dev.rizurinn.rustcorder.Core
import dev.rizurinn.rustcorder.MainActivity
import dev.rizurinn.rustcorder.R
import dev.rizurinn.rustcorder.Settings
import java.io.File

/** Owns the Android side of a recording. Encoding, mixing and saving happen in [Core]. */
class ScreenRecordService : Service() {

    enum class State { IDLE, RECORDING, PAUSED, PROCESSING }

    companion object {
        private const val TAG = "ScreenRecordService"
        private const val NOTIFICATION_ID = 1337
        private const val CHANNEL_ID = "screen_record_service_channel"

        /** Must match `RATE` in `rust/src/audio.rs`. */
        private const val SAMPLE_RATE = 48000

        const val ACTION_START = "dev.rizurinn.rustcorder.service.ACTION_START"
        const val ACTION_STOP = "dev.rizurinn.rustcorder.service.ACTION_STOP"
        const val ACTION_PAUSE = "dev.rizurinn.rustcorder.service.ACTION_PAUSE"
        const val ACTION_RESUME = "dev.rizurinn.rustcorder.service.ACTION_RESUME"
        const val EXTRA_RESULT_DATA = "EXTRA_RESULT_DATA"

        // Main thread only, like everything else here.
        val listeners = ArrayList<Runnable>()
        var state = State.IDLE
            private set(value) {
                field = value
                listeners.toList().forEach { it.run() }
            }

        /** Handle of the running recording, or 0. */
        private var handle = 0L

        /** Recorded time without pauses. */
        fun elapsedMs(): Long = if (handle == 0L) 0 else Core.elapsedMs(handle)

        /** What the encoder records, which can be less than the settings ask for. */
        fun video(): String =
            if (handle == 0L) "" else "${Core.width(handle)}x${Core.height(handle)} @ ${Core.fps(handle)} FPS"
    }

    private val main = Handler(Looper.getMainLooper())
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var audioRecords = emptyList<AudioRecord>()
    private var turned = false
    private var landscapeSince = 0L
    private val turn = Runnable { makeLandscape() }

    private val screenListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) {}
        override fun onDisplayRemoved(displayId: Int) {}
        override fun onDisplayChanged(displayId: Int) {
            if (displayId == Display.DEFAULT_DISPLAY) followScreen()
        }
    }

    private val projectionCallback = object : MediaProjection.Callback() {
        override fun onStop() = stopRecording()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL_ID, "Screen Recording Service", NotificationManager.IMPORTANCE_LOW)
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_START -> if (state == State.IDLE) startRecording(intent)
            ACTION_STOP -> stopRecording()
            ACTION_PAUSE -> if (state == State.RECORDING) {
                // Without a surface the system stops composing frames for the recording.
                Core.pause(handle)
                display?.surface = null
                setState(State.PAUSED)
            }
            ACTION_RESUME -> if (state == State.PAUSED) {
                Core.resume(handle)
                display?.surface = Core.surface(handle)
                setState(State.RECORDING)
            }
        }
        if (state == State.IDLE) stopSelf()
        return START_NOT_STICKY
    }

    private fun setState(value: State) {
        state = value
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, notification())
    }

    private fun startRecording(intent: Intent) {
        try {
            val settings = Core.loadSettings(this)
            val audio = settings.audio != "None" &&
                checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
            val useMic = audio && settings.audio != "Internal"
            // Without the microphone type Android mutes the microphone once the app is in the background.
            val micType = if (useMic && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
            } else {
                0
            }
            startForeground(
                NOTIFICATION_ID, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION or micType
            )

            @Suppress("DEPRECATION")
            val data = intent.getParcelableExtra<Intent>(EXTRA_RESULT_DATA)!!
            val projection = getSystemService(MediaProjectionManager::class.java)
                .getMediaProjection(Activity.RESULT_OK, data)!!
            this.projection = projection
            projection.registerCallback(projectionCallback, main)

            val mic = if (useMic) microphone() else null
            val internal = if (audio && settings.audio != "Mic") playback(projection) else null
            audioRecords = listOfNotNull(mic, internal)
            handle = start(settings, mic, internal)

            display = projection.createVirtualDisplay(
                "ScreenRecordServiceDisplay", Core.width(handle), Core.height(handle), Core.screen(this).densityDpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, Core.surface(handle), null, null
            )
            setState(State.RECORDING)
            getSystemService(DisplayManager::class.java).registerDisplayListener(screenListener, main)
            followScreen()
        } catch (e: Exception) {
            Log.e(TAG, "Error starting recording", e)
            toast("Failed to launch screen recorder: ${e.localizedMessage}")
            if (handle != 0L) stopRecording() else release()
        }
    }

    private fun start(settings: Settings, mic: AudioRecord?, internal: AudioRecord?): Long {
        val screen = Core.screen(this)
        turned = false
        fun public(type: String) = File(Environment.getExternalStoragePublicDirectory(type), "ScreenRecorder").path
        fun private(type: String) = (getExternalFilesDir(type) ?: filesDir).path
        val movies = Environment.DIRECTORY_MOVIES
        val music = Environment.DIRECTORY_MUSIC
        return Core.start(
            settings, screen.widthPixels, screen.heightPixels, "Record_${System.currentTimeMillis()}",
            arrayOf(public(movies), private(movies)),
            arrayOf(public(movies), public(music), private(music)),
            mic, internal,
        )
    }

    @SuppressLint("MissingPermission") // checked in startRecording
    private fun audioRecord(channels: Int, configure: AudioRecord.Builder.() -> Unit): AudioRecord? = try {
        val encoding = AudioFormat.ENCODING_PCM_16BIT
        val format = AudioFormat.Builder().setEncoding(encoding).setSampleRate(SAMPLE_RATE).setChannelMask(channels)
        // Holds several of the blocks the Rust library reads, so a short stall loses no sound.
        val buffer = AudioRecord.getMinBufferSize(SAMPLE_RATE, channels, encoding).coerceAtLeast(65536)
        AudioRecord.Builder().setAudioFormat(format.build()).setBufferSizeInBytes(buffer).apply(configure).build()
    } catch (e: Exception) {
        Log.e(TAG, "Audio source is not available", e)
        null
    }

    private fun microphone(): AudioRecord? {
        // CAMCORDER is clearer and is not affected by echo cancellation.
        return audioRecord(AudioFormat.CHANNEL_IN_MONO) { setAudioSource(MediaRecorder.AudioSource.CAMCORDER) }
            ?: audioRecord(AudioFormat.CHANNEL_IN_MONO) { setAudioSource(MediaRecorder.AudioSource.MIC) }
    }

    private fun playback(projection: MediaProjection) = audioRecord(AudioFormat.CHANNEL_IN_STEREO) {
        setAudioPlaybackCaptureConfig(
            AudioPlaybackCaptureConfiguration.Builder(projection)
                .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
                .addMatchingUsage(AudioAttributes.USAGE_GAME)
                .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
                .build()
        )
    }

    /**
     * One landscape part makes the whole video landscape, because a file has one shape and
     * a portrait picture loses less in a landscape frame than the other way round.
     */
    private fun followScreen() {
        val screen = Core.screen(this)
        val landscape = screen.widthPixels > screen.heightPixels
        if (!landscape || turned || handle == 0L || Core.width(handle) >= Core.height(handle)) {
            main.removeCallbacks(turn)
        } else if (!main.hasCallbacks(turn)) {
            // Tilting the phone by accident must not change the video.
            landscapeSince = elapsedMs()
            main.postDelayed(turn, 1000)
        }
    }

    private fun makeLandscape() {
        if (handle == 0L) return
        turned = true
        val screen = Core.screen(this)
        try {
            Core.turn(handle, screen.widthPixels, screen.heightPixels, landscapeSince)
        } catch (e: Exception) {
            Log.e(TAG, "Recording stays portrait", e)
        }
        display?.resize(Core.width(handle), Core.height(handle), screen.densityDpi)
        if (state == State.RECORDING) display?.surface = Core.surface(handle)
    }

    private fun stopRecording() {
        val recording = handle
        if (recording == 0L) return
        handle = 0
        // Slow encoders would otherwise take in frames that come after the stop.
        display?.surface = null
        setState(State.PROCESSING)
        val db = Core.db(this)
        Thread {
            var error: String? = null
            try {
                // Ends a read that would otherwise wait for more sound.
                audioRecords.forEach { it.stop() }
                val files = Core.stop(recording, db)
                MediaScannerConnection.scanFile(applicationContext, files, null, null)
            } catch (e: Exception) {
                Log.e(TAG, "Error saving recording", e)
                error = "Failed to save the recording: ${e.localizedMessage}"
            }
            main.post {
                error?.let(::toast)
                release()
            }
        }.start()
    }

    private fun release() {
        getSystemService(DisplayManager::class.java).unregisterDisplayListener(screenListener)
        main.removeCallbacks(turn)
        display?.release()
        display = null
        audioRecords.forEach { it.release() }
        audioRecords = emptyList()
        projection?.unregisterCallback(projectionCallback)
        projection?.stop()
        projection = null
        state = State.IDLE
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        stopRecording()
        super.onDestroy()
    }

    private fun toast(text: String) = Toast.makeText(applicationContext, text, Toast.LENGTH_LONG).show()

    private fun notification(): Notification {
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val builder = Notification.Builder(this, CHANNEL_ID)
            .setContentTitle("Screen Recorder")
            .setSmallIcon(R.drawable.ic_videocam)
            .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), flags))
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(Notification.CATEGORY_SERVICE)
            .setVisibility(Notification.VISIBILITY_PUBLIC)

        fun action(code: Int, icon: Int, title: String, action: String) {
            val intent = Intent(this, ScreenRecordService::class.java).setAction(action)
            val pending = PendingIntent.getService(this, code, intent, flags)
            builder.addAction(Notification.Action.Builder(Icon.createWithResource(this, icon), title, pending).build())
        }

        val elapsed = elapsedMs()
        when (state) {
            State.IDLE -> builder.setContentText("Preparing screen recording...")
            State.PROCESSING -> builder.setContentText("Saving and finalizing recording...")
            State.RECORDING -> {
                // The system counts the time, so the notification needs no update every second.
                builder.setContentText("Recording screen").setUsesChronometer(true).setShowWhen(true)
                    .setWhen(System.currentTimeMillis() - elapsed)
                action(1, R.drawable.ic_stop, "Stop", ACTION_STOP)
                action(2, R.drawable.ic_pause, "Pause", ACTION_PAUSE)
            }
            State.PAUSED -> {
                builder.setContentText("Recording paused: ${DateUtils.formatElapsedTime(elapsed / 1000)}")
                action(1, R.drawable.ic_stop, "Stop", ACTION_STOP)
                action(3, R.drawable.ic_resume, "Resume", ACTION_RESUME)
            }
        }
        return builder.build()
    }
}
