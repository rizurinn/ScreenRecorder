use crate::audio::{self, BLOCK, CHANNELS, Correction, RATE};
use crate::clock::Clock;
use crate::media::{Encoder, Muxer, Result, Track, Window};
use crate::reshape::{Turn, to_landscape};
use crate::settings::{Codec, Video, select_video};
use jni::objects::{GlobalRef, JByteBuffer, JMethodID, JValue};
use jni::signature::{Primitive, ReturnType};
use jni::{JNIEnv, JavaVM};
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Same clock as the frame timestamps of a virtual display.
#[allow(clippy::unnecessary_cast)] // `c_long` is 32 bit on armv7
pub fn now_us() -> i64 {
    let mut t = Timespec { sec: 0, nsec: 0 };
    unsafe { clock_gettime(1, &mut t) };
    t.sec as i64 * 1_000_000 + t.nsec as i64 / 1000
}

#[repr(C)]
struct Timespec {
    sec: std::ffi::c_long,
    nsec: std::ffi::c_long,
}

unsafe extern "C" {
    fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
}

pub struct Config {
    pub codec: String,
    pub video: Video,
    pub screen: (i32, i32),
    /// Tried in order.
    pub video_dirs: Vec<PathBuf>,
    pub audio_dirs: Vec<PathBuf>,
    pub name: String,
    pub merge: bool,
}

/// The `AudioRecord` objects, created by Kotlin.
pub struct Sources {
    pub vm: JavaVM,
    pub mic: Option<GlobalRef>,
    pub internal: Option<GlobalRef>,
}

struct Shared {
    clock: Mutex<Clock>,
    stopping: AtomicBool,
    /// The encoder that takes over after a turn to landscape, once the first one is drained.
    next: Mutex<Option<Arc<Encoder>>>,
}

pub struct Recorder {
    /// What the current encoder records. The size changes when the screen turns to landscape.
    pub video: Video,
    first: Video,
    since: i64,
    pub codec: String,
    pub window: Window,
    pub path: PathBuf,
    pub wav: Option<PathBuf>,
    shared: Arc<Shared>,
    encoder: Arc<Encoder>,
    muxer: Arc<Muxer>,
    video_thread: JoinHandle<Track>,
    audio_thread: Option<JoinHandle<()>>,
}

fn open(codec: &Codec, video: Video, screen: (i32, i32)) -> Result<(Video, (Encoder, Window))> {
    select_video(video, screen.0, screen.1, |v| {
        Encoder::video(codec, v)
            .inspect_err(|e| log(&format!("{}x{} at {} FPS refused: {e}", v.width, v.height, v.fps)))
    })
}

fn create(dirs: &[PathBuf], name: &str) -> Result<(PathBuf, File)> {
    let mut error = String::from("No folder to save to");
    for dir in dirs {
        let path = dir.join(name);
        let _ = fs::create_dir_all(dir);
        // Left over when the app was killed in the middle of `to_landscape`. The original is still there.
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with("New_Record_") {
                let _ = fs::remove_file(entry.path());
            }
        }
        match OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) => error = format!("{}: {e}", path.display()),
        }
    }
    Err(error)
}

impl Recorder {
    pub fn start(config: Config, sources: Sources) -> Result<Recorder> {
        let codec = Codec::from_name(&config.codec);
        let (video, (encoder, window)) = open(&codec, config.video, config.screen)?;

        let has_audio = sources.mic.is_some() || sources.internal.is_some();
        let merged_audio = has_audio && config.merge;
        let audio_encoder = if merged_audio { Some(Encoder::audio(codec.webm)?) } else { None };

        let (path, file) = create(&config.video_dirs, &format!("{}.{}", config.name, codec.extension()))?;
        let result = (|| {
            let muxer = Arc::new(Muxer::new(file, codec.webm, 1 + merged_audio as usize)?);
            let (sink, wav) = if let Some(encoder) = audio_encoder {
                (Some(Sink::Track(encoder, Track::new(muxer.clone()))), None)
            } else if has_audio {
                let (path, mut file) = create(&config.audio_dirs, &format!("{}_audio.wav", config.name))?;
                file.write_all(&audio::wav_header(0)).map_err(|e| e.to_string())?;
                (Some(Sink::Wav(file)), Some(path))
            } else {
                (None, None)
            };
            Ok((muxer, sink, wav))
        })();
        let (muxer, sink, wav) = match result {
            Ok(parts) => parts,
            Err(e) => {
                let _ = fs::remove_file(&path);
                return Err(e);
            }
        };

        let shared = Arc::new(Shared {
            clock: Mutex::new(Clock::new(now_us())),
            stopping: AtomicBool::new(false),
            next: Mutex::default(),
        });
        let encoder = Arc::new(encoder);
        let track = Track::new(muxer.clone());
        let video_thread = {
            let (shared, encoder) = (shared.clone(), encoder.clone());
            thread::spawn(move || record_video(&shared, encoder, track))
        };
        let audio_thread = sink.map(|sink| {
            let shared = shared.clone();
            thread::spawn(move || record_audio(&shared, sources, sink))
        });
        Ok(Recorder {
            video,
            first: video,
            since: 0,
            codec: config.codec,
            window,
            path,
            wav,
            shared,
            encoder,
            muxer,
            video_thread,
            audio_thread,
        })
    }

    pub fn pause(&self) {
        self.shared.clock.lock().unwrap().pause(now_us());
    }

    pub fn resume(&self) {
        self.shared.clock.lock().unwrap().resume(now_us());
    }

    /// Makes a portrait recording landscape from here on. `stop` brings the start into the same shape.
    /// After an error the old size stays in use. `since` is the recording time when the screen turned.
    pub fn turn(&mut self, screen: (i32, i32), since: i64) -> Result<()> {
        let (video, (encoder, window)) = open(&Codec::from_name(&self.codec), self.video, screen)?;
        let encoder = Arc::new(encoder);
        *self.shared.next.lock().unwrap() = Some(encoder.clone());
        self.encoder.end_video();
        (self.video, self.encoder, self.window) = (video, encoder, window);
        self.since = since;
        Ok(())
    }

    pub fn elapsed_us(&self) -> i64 {
        self.shared.clock.lock().unwrap().map(now_us())
    }

    /// Finishes the files. The ones that hold a recording stay on disk.
    pub fn stop(self, env: &mut JNIEnv) -> Finished {
        let end = self.elapsed_us();
        self.shared.stopping.store(true, Ordering::Relaxed);
        self.encoder.end_video();
        // Without any frame, dropping the track here lets a waiting audio thread go on.
        let track = self.video_thread.join().ok().filter(Track::added);
        let has_video = track.is_some();
        let codec = Codec::from_name(&self.codec);
        let turn = track.as_ref().and_then(|t| {
            let lead = t.turned.filter(|&lead| t.frames > lead)?;
            Some(Turn { lead, frames: t.frames, from: self.first, to: self.video, start: t.first_pts, since: self.since, end })
        });
        if let Some(thread) = self.audio_thread {
            let _ = thread.join();
        }
        if let Some(mut track) = track
            && !codec.webm
        {
            track.extend_to(end);
        }
        let error = self.muxer.stop().err().or((!has_video).then(|| "The video could not be recorded".into()));
        if error.is_some() {
            let _ = fs::remove_file(&self.path);
        }
        // Phones have few hardware encoders, so these have to go before the next step opens one.
        drop((self.encoder, self.window, self.muxer));
        let mut video = self.first;
        if let Some(turn) = turn.filter(|_| error.is_none()) {
            match to_landscape(env, &self.path, &codec, &turn) {
                Ok(()) => video = turn.to,
                Err(e) => log(&format!("The start of the video keeps its shape: {e}")),
            }
        }
        Finished { error, duration_ms: end / 1000, path: self.path, wav: self.wav, video, codec: self.codec }
    }
}

pub struct Finished {
    pub error: Option<String>,
    pub duration_ms: i64,
    pub path: PathBuf,
    pub wav: Option<PathBuf>,
    pub video: Video,
    pub codec: String,
}

pub fn size(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

fn record_video(shared: &Shared, mut encoder: Arc<Encoder>, mut track: Track) -> Track {
    let mut previous = None;
    loop {
        let mut waits = 0;
        // An encoder that ignores the end of stream must not block the next one or the stop for ever.
        while waits < 3 {
            let time = |ts| {
                // The first frame shows that the display has left the old surface. Closing it earlier can stop the picture.
                previous = None;
                shared.clock.lock().unwrap().map(ts)
            };
            match encoder.drain(&mut track, 1_000_000, time) {
                Ok(false) => {
                    let ending = shared.stopping.load(Ordering::Relaxed) || !shared.next.lock().unwrap().is_none();
                    waits += ending as i32;
                }
                Ok(true) => break,
                Err(e) => {
                    log(&format!("Video: {e}"));
                    break;
                }
            }
        }
        match shared.next.lock().unwrap().take() {
            Some(next) => {
                previous = Some(std::mem::replace(&mut encoder, next));
                track.turned = Some(track.frames);
            }
            None => return track,
        }
    }
}

enum Sink {
    Track(Encoder, Track),
    Wav(File),
}

impl Sink {
    /// `written` is the number of frames before these samples. No samples ends the stream.
    fn write(&mut self, samples: &[i16], written: i64) -> Result<()> {
        // SAFETY: any i16 slice is valid as bytes. Android is little endian, as WAV wants.
        let bytes = unsafe { std::slice::from_raw_parts(samples.as_ptr().cast(), size_of_val(samples)) };
        match self {
            Sink::Wav(file) => file.write_all(bytes).map_err(|e| e.to_string()),
            Sink::Track(encoder, track) => {
                while !encoder.queue(bytes, written * 1_000_000 / RATE as i64, 10_000)? {
                    encoder.drain(track, 0, |ts| ts)?;
                }
                encoder.drain(track, 0, |ts| ts).map(|_| ())
            }
        }
    }

    fn finish(mut self, written: i64) -> Result<()> {
        if let Sink::Track(..) = self {
            self.write(&[], written)?;
        }
        match self {
            Sink::Wav(mut file) => {
                file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
                let header = audio::wav_header(written as u64 * CHANNELS as u64 * 2);
                file.write_all(&header).map_err(|e| e.to_string())
            }
            Sink::Track(encoder, mut track) => {
                encoder.drain(&mut track, 1_000_000, |ts| ts).map(|_| ())
            }
        }
    }
}

/// One `AudioRecord` with the buffer it reads into.
struct Input {
    record: GlobalRef,
    buffer: JByteBufferRef,
    read: JMethodID,
    samples: Box<[i16]>,
}

struct JByteBufferRef(GlobalRef);

impl Input {
    fn start(env: &mut JNIEnv, record: Option<GlobalRef>, channels: usize) -> Option<Input> {
        let record = record?;
        let mut samples = vec![0i16; BLOCK * channels].into_boxed_slice();
        let result: jni::errors::Result<Input> = (|| {
            env.call_method(&record, "startRecording", "()V", &[])?;
            // SAFETY: the Java buffer is only used by `read`, while `samples` is alive.
            let buffer: JByteBuffer =
                unsafe { env.new_direct_byte_buffer(samples.as_mut_ptr().cast(), size_of_val(&*samples)) }?;
            let buffer = JByteBufferRef(env.new_global_ref(buffer)?);
            let read = env.get_method_id("android/media/AudioRecord", "read", "(Ljava/nio/ByteBuffer;I)I")?;
            Ok(Input { record, buffer, read, samples })
        })();
        result
            .inspect_err(|e| {
                let _ = env.exception_clear();
                log(&format!("Audio source did not start: {e}"));
            })
            .ok()
    }

    /// Blocks until a full block is there. Returns no samples when the source failed.
    fn read(&mut self, env: &mut JNIEnv) -> &[i16] {
        let args = [JValue::Object(self.buffer.0.as_obj()).as_jni(), JValue::Int(size_of_val(&*self.samples) as i32).as_jni()];
        // SAFETY: the method ID and the arguments match AudioRecord.read(ByteBuffer, int).
        let bytes = unsafe {
            env.call_method_unchecked(&self.record, self.read, ReturnType::Primitive(Primitive::Int), &args)
        }
        .and_then(|v| v.i())
        .unwrap_or_else(|_| {
            let _ = env.exception_clear();
            0
        });
        &self.samples[..bytes.max(0) as usize / 2]
    }
}

fn record_audio(shared: &Shared, sources: Sources, mut sink: Sink) {
    let Sources { vm, mic, internal } = sources;
    let mut written = 0i64;
    let result = (|| {
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        let mut mic = Input::start(&mut env, mic, 1);
        let mut internal = Input::start(&mut env, internal, CHANNELS);
        let silence = [0i16; BLOCK * CHANNELS];
        let mut mixed = [0i16; BLOCK * CHANNELS];
        while !shared.stopping.load(Ordering::Relaxed) {
            let m = mic.as_mut().map_or(&[][..], |i| i.read(&mut env));
            let i = internal.as_mut().map_or(&[][..], |i| i.read(&mut env));
            let frames = m.len().max(i.len() / CHANNELS);
            if frames == 0 {
                thread::sleep(Duration::from_millis(10));
            }
            let (paused, now) = {
                let clock = shared.clock.lock().unwrap();
                (clock.paused(), clock.map(now_us()))
            };
            if paused {
                continue;
            }
            match audio::correction(written, now) {
                Correction::None => {}
                Correction::Drop => continue,
                Correction::Pad(mut missing) => {
                    while missing > 0 {
                        let n = missing.min(BLOCK);
                        sink.write(&silence[..n * CHANNELS], written)?;
                        written += n as i64;
                        missing -= n;
                    }
                }
            }
            if frames > 0 {
                let out = &mut mixed[..frames * CHANNELS];
                audio::mix(m, i, out);
                sink.write(out, written)?;
                written += frames as i64;
            }
        }
        Ok::<_, String>(())
    })();
    if let Err(e) = result.and_then(|_| sink.finish(written)) {
        log(&format!("Audio: {e}"));
    }
}

pub fn log(message: &str) {
    let text = std::ffi::CString::new(message.replace('\0', " ")).unwrap();
    unsafe { ndk_sys::__android_log_write(6, c"Recorder".as_ptr(), text.as_ptr()) };
}
