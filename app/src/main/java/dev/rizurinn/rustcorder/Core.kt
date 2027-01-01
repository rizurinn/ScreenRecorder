package dev.rizurinn.rustcorder

import android.content.Context
import android.content.SharedPreferences
import android.database.sqlite.SQLiteDatabase
import android.hardware.display.DisplayManager
import android.util.DisplayMetrics
import android.view.Display
import android.view.Surface

/** Created and read by the Rust library. */
class Settings(
    @JvmField var width: Int,
    @JvmField var height: Int,
    @JvmField var fps: Int,
    @JvmField var codec: String,
    @JvmField var bitrate: Int,
    /** "None", "Mic", "Internal" or "Both". */
    @JvmField var audio: String,
    @JvmField var merge: Boolean,
)

/** Created and read by the Rust library. */
class Recording(
    @JvmField val id: Int,
    @JvmField val path: String,
    @JvmField val name: String,
    @JvmField val resolution: String,
    @JvmField val fps: Int,
    @JvmField val encoder: String,
    @JvmField val timestamp: Long,
    @JvmField val size: Long,
)

/** The Rust library, see `rust/src/lib.rs`. Failures arrive as RuntimeException. */
object Core {
    init {
        System.loadLibrary("recorder")
    }

    /** Height for a preset width, given the screen's long side divided by its short side. */
    @JvmStatic external fun presetHeight(width: Int, aspect: Double): Int
    @JvmStatic external fun loadSettings(prefs: SharedPreferences, aspect: Double): Settings
    @JvmStatic external fun saveSettings(prefs: SharedPreferences, settings: Settings)

    /** Newest first. */
    @JvmStatic external fun history(db: SQLiteDatabase): Array<Recording>

    /** Deletes the file and its history entry. */
    @JvmStatic external fun delete(db: SQLiteDatabase, recording: Recording)

    /**
     * Starts the encoders and returns a handle for the calls below.
     * The directories are tried in order. [mic] and [internal] are `AudioRecord` objects or null.
     */
    @JvmStatic external fun start(
        settings: Settings, screenWidth: Int, screenHeight: Int, name: String,
        videoDirs: Array<String>, audioDirs: Array<String>, mic: Any?, internal: Any?,
    ): Long

    @JvmStatic external fun surface(handle: Long): Surface
    @JvmStatic external fun width(handle: Long): Int
    @JvmStatic external fun height(handle: Long): Int
    @JvmStatic external fun fps(handle: Long): Int

    /**
     * Makes a portrait recording landscape, with a new [surface], [width] and [height]. [stop] then brings
     * the start of the video into the same shape. [sinceMs] is the [elapsedMs] when the screen turned.
     */
    @JvmStatic external fun turn(handle: Long, screenWidth: Int, screenHeight: Int, sinceMs: Long)
    @JvmStatic external fun pause(handle: Long)
    @JvmStatic external fun resume(handle: Long)
    @JvmStatic external fun elapsedMs(handle: Long): Long

    /** Blocks until the files are saved and in the history. Returns their paths. The handle is invalid afterwards. */
    @JvmStatic external fun stop(handle: Long, db: SQLiteDatabase): Array<String>

    private var database: SQLiteDatabase? = null

    @Synchronized
    fun db(context: Context): SQLiteDatabase = database
        ?: context.applicationContext.openOrCreateDatabase("screen_recorder_database", Context.MODE_PRIVATE, null)
            .also { database = it }

    fun prefs(context: Context): SharedPreferences =
        context.getSharedPreferences("screen_recorder_prefs", Context.MODE_PRIVATE)

    fun screen(context: Context): DisplayMetrics = DisplayMetrics().also {
        @Suppress("DEPRECATION")
        context.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY).getRealMetrics(it)
    }

    fun aspect(context: Context): Double = screen(context).run {
        maxOf(widthPixels, heightPixels).toDouble() / minOf(widthPixels, heightPixels)
    }

    fun loadSettings(context: Context): Settings = loadSettings(prefs(context), aspect(context))
}
