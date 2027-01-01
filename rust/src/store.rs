//! Settings and history, kept in the platform `SharedPreferences` and `SQLiteDatabase` of the app.

use crate::settings::{DEFAULT_CODEC, preset_height};
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JObjectArray, JString, JValue};
use std::path::Path;

const STRING: &str = "Ljava/lang/String;";

fn get_int(env: &mut JNIEnv, prefs: &JObject, key: &str, default: i32) -> Result<i32> {
    let key = env.new_string(key)?;
    env.call_method(prefs, "getInt", "(Ljava/lang/String;I)I", &[(&key).into(), default.into()])?.i()
}

fn get_bool(env: &mut JNIEnv, prefs: &JObject, key: &str, default: bool) -> Result<bool> {
    let key = env.new_string(key)?;
    env.call_method(prefs, "getBoolean", "(Ljava/lang/String;Z)Z", &[(&key).into(), default.into()])?.z()
}

fn get_string<'a>(env: &mut JNIEnv<'a>, prefs: &JObject, key: &str, default: &str) -> Result<JObject<'a>> {
    let (key, default) = (env.new_string(key)?, env.new_string(default)?);
    let sig = "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;";
    env.call_method(prefs, "getString", sig, &[(&key).into(), (&default).into()])?.l()
}

pub fn load_settings<'a>(env: &mut JNIEnv<'a>, prefs: &JObject, aspect: f64) -> Result<JObject<'a>> {
    let width = get_int(env, prefs, "resolution_width", 1080)?;
    let height = get_int(env, prefs, "resolution_height", preset_height(1080, aspect))?;
    let fps = get_int(env, prefs, "fps", 30)?;
    let codec = get_string(env, prefs, "video_encoding", DEFAULT_CODEC)?;
    let bitrate = get_int(env, prefs, "bitrate", 8_000_000)?;
    // Early versions only stored whether the microphone was on.
    let mic = get_bool(env, prefs, "record_audio", false)?;
    let audio = get_string(env, prefs, "audio_source", if mic { "Mic" } else { "None" })?;
    let merge = get_bool(env, prefs, "merge_audio_video", true)?;
    env.new_object(
        "dev/rizurinn/rustcorder/Settings",
        "(IIILjava/lang/String;ILjava/lang/String;Z)V",
        &[
            width.into(), height.into(), fps.into(), (&codec).into(), bitrate.into(), (&audio).into(), merge.into(),
        ],
    )
}

pub fn save_settings(env: &mut JNIEnv, prefs: &JObject, settings: &JObject) -> Result<()> {
    let editor = env.call_method(prefs, "edit", "()Landroid/content/SharedPreferences$Editor;", &[])?.l()?;
    for (key, field) in
        [("resolution_width", "width"), ("resolution_height", "height"), ("fps", "fps"), ("bitrate", "bitrate")]
    {
        let (key, value) = (env.new_string(key)?, env.get_field(settings, field, "I")?);
        let sig = "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;";
        env.call_method(&editor, "putInt", sig, &[(&key).into(), value.borrow()])?;
    }
    for (key, field) in [("video_encoding", "codec"), ("audio_source", "audio")] {
        let (key, value) = (env.new_string(key)?, env.get_field(settings, field, STRING)?);
        let sig = "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;";
        env.call_method(&editor, "putString", sig, &[(&key).into(), value.borrow()])?;
    }
    let (key, merge) = (env.new_string("merge_audio_video")?, env.get_field(settings, "merge", "Z")?);
    let sig = "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;";
    env.call_method(&editor, "putBoolean", sig, &[(&key).into(), merge.borrow()])?;
    env.call_method(&editor, "apply", "()V", &[])?;
    Ok(())
}

fn exec(env: &mut JNIEnv, db: &JObject, sql: &str, args: &[&str]) -> Result<()> {
    let sql = env.new_string(sql)?;
    let array = env.new_object_array(args.len() as i32, "java/lang/String", JObject::null())?;
    for (i, arg) in args.iter().enumerate() {
        let arg = env.new_string(arg)?;
        env.set_object_array_element(&array, i as i32, arg)?;
    }
    env.call_method(db, "execSQL", "(Ljava/lang/String;[Ljava/lang/Object;)V", &[(&sql).into(), (&array).into()])?;
    Ok(())
}

/// The table as Room created it in earlier versions, so an existing history keeps working.
fn create_table(env: &mut JNIEnv, db: &JObject) -> Result<()> {
    exec(
        env,
        db,
        "CREATE TABLE IF NOT EXISTS recordings (id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, \
         filePath TEXT NOT NULL, fileName TEXT NOT NULL, durationMs INTEGER NOT NULL, resolution TEXT NOT NULL, \
         fps INTEGER NOT NULL, encoder TEXT NOT NULL, timestamp INTEGER NOT NULL, fileSize INTEGER NOT NULL)",
        &[],
    )
}

pub struct Entry<'a> {
    pub path: &'a Path,
    pub duration_ms: i64,
    pub resolution: String,
    pub fps: i32,
    pub encoder: &'a str,
    pub size: u64,
}

pub fn insert(env: &mut JNIEnv, db: &JObject, e: &Entry) -> Result<()> {
    create_table(env, db)?;
    let name = e.path.file_name().unwrap_or_default().to_string_lossy();
    exec(
        env,
        db,
        "INSERT INTO recordings (filePath, fileName, durationMs, resolution, fps, encoder, timestamp, fileSize) \
         VALUES (?, ?, ?, ?, ?, ?, CAST(strftime('%s', 'now') AS INTEGER) * 1000, ?)",
        &[
            &e.path.to_string_lossy(), &name, &e.duration_ms.to_string(), &e.resolution, &e.fps.to_string(),
            e.encoder, &e.size.to_string(),
        ],
    )
}

pub fn history<'a>(env: &mut JNIEnv<'a>, db: &JObject) -> Result<JObjectArray<'a>> {
    create_table(env, db)?;
    let sql = env.new_string(
        "SELECT id, filePath, fileName, resolution, fps, encoder, timestamp, fileSize \
         FROM recordings ORDER BY timestamp DESC, id DESC",
    )?;
    let sig = "(Ljava/lang/String;[Ljava/lang/String;)Landroid/database/Cursor;";
    let cursor = env.call_method(db, "rawQuery", sig, &[(&sql).into(), JValue::Object(&JObject::null())])?.l()?;
    let count = env.call_method(&cursor, "getCount", "()I", &[])?.i()?;
    let rows = env.new_object_array(count, "dev/rizurinn/rustcorder/Recording", JObject::null())?;
    for i in 0..count {
        env.with_local_frame(16, |env| {
            env.call_method(&cursor, "moveToNext", "()Z", &[])?;
            let int = |env: &mut JNIEnv, c: i32| env.call_method(&cursor, "getInt", "(I)I", &[c.into()])?.i();
            let long = |env: &mut JNIEnv, c: i32| env.call_method(&cursor, "getLong", "(I)J", &[c.into()])?.j();
            let (id, fps) = (int(env, 0)?, int(env, 4)?);
            let (time, size) = (long(env, 6)?, long(env, 7)?);
            let mut text = |c: i32| {
                env.call_method(&cursor, "getString", "(I)Ljava/lang/String;", &[c.into()])?.l()
            };
            let (path, name, resolution, encoder) = (text(1)?, text(2)?, text(3)?, text(5)?);
            let row = env.new_object(
                "dev/rizurinn/rustcorder/Recording",
                "(ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;JJ)V",
                &[
                    id.into(), (&path).into(), (&name).into(), (&resolution).into(), fps.into(), (&encoder).into(),
                    time.into(), size.into(),
                ],
            )?;
            env.set_object_array_element(&rows, i, row)
        })?;
    }
    env.call_method(&cursor, "close", "()V", &[])?;
    Ok(rows)
}

pub fn delete(env: &mut JNIEnv, db: &JObject, recording: &JObject) -> Result<()> {
    let path: JString = env.get_field(recording, "path", STRING)?.l()?.into();
    let path: String = env.get_string(&path)?.into();
    let id = env.get_field(recording, "id", "I")?.i()?;
    let _ = std::fs::remove_file(path);
    exec(env, db, "DELETE FROM recordings WHERE id = ?", &[&id.to_string()])
}
