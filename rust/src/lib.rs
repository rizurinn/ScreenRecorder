#![cfg_attr(not(target_os = "android"), allow(dead_code))]
mod audio;
mod clock;
mod mp4;
mod settings;

#[cfg(target_os = "android")]
mod media;
#[cfg(target_os = "android")]
mod recorder;
#[cfg(target_os = "android")]
mod reshape;
#[cfg(target_os = "android")]
mod store;

/// The native methods of `dev.rizurinn.rustcorder.Core`.
#[cfg(target_os = "android")]
mod bridge {
    use crate::recorder::{Config, Recorder, Sources, size};
    use crate::settings::{Video, preset_height};
    use crate::store::{self, Entry};
    use jni::JNIEnv;
    use jni::objects::{GlobalRef, JClass, JObject, JObjectArray, JString};
    use jni::sys::{jdouble, jint, jlong, jobject, jobjectArray};
    use std::path::PathBuf;
    use std::ptr;

    type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

    /// Turns an error into a Java exception. An exception that is already pending stays as it is.
    fn throwing<T>(env: &mut JNIEnv, fallback: T, body: impl FnOnce(&mut JNIEnv) -> Outcome<T>) -> T {
        body(env).unwrap_or_else(|e| {
            if !env.exception_check().unwrap_or(false) {
                let _ = env.throw_new("java/lang/RuntimeException", e.to_string());
            }
            fallback
        })
    }

    /// # Safety
    /// `handle` must come from `start` and must not have been given to `stop`.
    unsafe fn recorder<'a>(handle: jlong) -> &'a Recorder {
        unsafe { &*(handle as *const Recorder) }
    }

    fn global(env: &mut JNIEnv, object: &JObject) -> Outcome<Option<GlobalRef>> {
        Ok(if object.is_null() { None } else { Some(env.new_global_ref(object)?) })
    }

    fn strings(env: &mut JNIEnv, array: &JObjectArray) -> Outcome<Vec<PathBuf>> {
        let mut out = Vec::new();
        for i in 0..env.get_array_length(array)? {
            let item: JString = env.get_object_array_element(array, i)?.into();
            out.push(String::from(env.get_string(&item)?).into());
        }
        Ok(out)
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_presetHeight(
        _: JNIEnv, _: JClass, width: jint, aspect: jdouble,
    ) -> jint {
        preset_height(width, aspect)
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_loadSettings(
        mut env: JNIEnv, _: JClass, prefs: JObject, aspect: jdouble,
    ) -> jobject {
        throwing(&mut env, ptr::null_mut(), |env| Ok(store::load_settings(env, &prefs, aspect)?.into_raw()))
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_saveSettings(
        mut env: JNIEnv, _: JClass, prefs: JObject, settings: JObject,
    ) {
        throwing(&mut env, (), |env| Ok(store::save_settings(env, &prefs, &settings)?))
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_history(mut env: JNIEnv, _: JClass, db: JObject) -> jobjectArray {
        throwing(&mut env, ptr::null_mut(), |env| Ok(store::history(env, &db)?.into_raw()))
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_delete(mut env: JNIEnv, _: JClass, db: JObject, recording: JObject) {
        throwing(&mut env, (), |env| Ok(store::delete(env, &db, &recording)?))
    }

    #[unsafe(no_mangle)]
    #[allow(clippy::too_many_arguments)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_start(
        mut env: JNIEnv, _: JClass, settings: JObject, screen_w: jint, screen_h: jint, name: JString,
        video_dirs: JObjectArray, audio_dirs: JObjectArray, mic: JObject, internal: JObject,
    ) -> jlong {
        throwing(&mut env, 0, |env| {
            let mut int = |field| env.get_field(&settings, field, "I")?.i();
            let video =
                Video { width: int("width")?, height: int("height")?, fps: int("fps")?, bitrate: int("bitrate")? };
            let codec: JString = env.get_field(&settings, "codec", "Ljava/lang/String;")?.l()?.into();
            let config = Config {
                codec: env.get_string(&codec)?.into(),
                video,
                screen: (screen_w, screen_h),
                video_dirs: strings(env, &video_dirs)?,
                audio_dirs: strings(env, &audio_dirs)?,
                name: env.get_string(&name)?.into(),
                merge: env.get_field(&settings, "merge", "Z")?.z()?,
            };
            let sources =
                Sources { vm: env.get_java_vm()?, mic: global(env, &mic)?, internal: global(env, &internal)? };
            Ok(Box::into_raw(Box::new(Recorder::start(config, sources)?)) as jlong)
        })
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_surface(env: JNIEnv, _: JClass, handle: jlong) -> jobject {
        unsafe { ndk_sys::ANativeWindow_toSurface(env.get_raw().cast(), recorder(handle).window.0).cast() }
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_width(_: JNIEnv, _: JClass, handle: jlong) -> jint {
        unsafe { recorder(handle) }.video.width
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_height(_: JNIEnv, _: JClass, handle: jlong) -> jint {
        unsafe { recorder(handle) }.video.height
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_fps(_: JNIEnv, _: JClass, handle: jlong) -> jint {
        unsafe { recorder(handle) }.video.fps
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_turn(
        mut env: JNIEnv, _: JClass, handle: jlong, screen_w: jint, screen_h: jint, since_ms: jlong,
    ) {
        // SAFETY: as for `recorder`. Kotlin makes all calls before `stop` on its main thread, so nothing else has a reference.
        let recorder = unsafe { &mut *(handle as *mut Recorder) };
        throwing(&mut env, (), |_| Ok(recorder.turn((screen_w, screen_h), since_ms * 1000)?))
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_pause(_: JNIEnv, _: JClass, handle: jlong) {
        unsafe { recorder(handle) }.pause();
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_resume(_: JNIEnv, _: JClass, handle: jlong) {
        unsafe { recorder(handle) }.resume();
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_elapsedMs(_: JNIEnv, _: JClass, handle: jlong) -> jlong {
        unsafe { recorder(handle) }.elapsed_us() / 1000
    }

    /// Saves the files, adds them to the history and returns their paths. The handle is gone afterwards.
    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_rizurinn_rustcorder_Core_stop(
        mut env: JNIEnv, _: JClass, handle: jlong, db: JObject,
    ) -> jobjectArray {
        throwing(&mut env, ptr::null_mut(), |env| {
            // SAFETY: `start` made this pointer, and Kotlin calls `stop` once per handle.
            let done = unsafe { Box::from_raw(handle as *mut Recorder) }.stop(env);
            let mut paths = Vec::new();
            if done.error.is_none() {
                let v = done.video;
                let entry = Entry {
                    path: &done.path,
                    duration_ms: done.duration_ms,
                    resolution: format!("{}x{}", v.width, v.height),
                    fps: v.fps,
                    encoder: &done.codec,
                    size: size(&done.path),
                };
                store::insert(env, &db, &entry)?;
                paths.push(&done.path);
            }
            if let Some(wav) = &done.wav {
                let entry = Entry {
                    path: wav,
                    duration_ms: done.duration_ms,
                    resolution: "Audio Only".into(),
                    fps: 0,
                    encoder: "WAV / PCM",
                    size: size(wav),
                };
                store::insert(env, &db, &entry)?;
                paths.push(wav);
            }
            if let Some(e) = done.error {
                return Err(e.into());
            }
            let array = env.new_object_array(paths.len() as i32, "java/lang/String", JObject::null())?;
            for (i, path) in paths.iter().enumerate() {
                let path = env.new_string(path.to_string_lossy())?;
                env.set_object_array_element(&array, i as i32, path)?;
            }
            Ok(array.into_raw())
        })
    }
}
