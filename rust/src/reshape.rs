//! Puts the portrait start of a recording into the landscape frame of the rest, so the file has one size.

use crate::media::{Encoder, Muxer, Output, Reader, Result, Track, Window};
use crate::mp4;
use crate::recorder::log;
use crate::settings::{Codec, Video, enlarged, placement};
use jni::JNIEnv;
use jni::objects::JObject;
use ndk_sys::*;
use std::ffi::{CStr, c_char, c_void};
use std::fs::{self, OpenOptions};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{ptr, thread};

/// What the recorder knows about the file.
pub struct Turn {
    /// Frames before the screen turned.
    pub lead: usize,
    /// All frames.
    pub frames: usize,
    /// Size of those frames.
    pub from: Video,
    /// Size of all later frames, and of the result.
    pub to: Video,
    /// Recording time of the first frame. Not every Android version reads it back from the file.
    pub start: i64,
    /// Recording time when the screen turned. The recorder follows a little later.
    pub since: i64,
    pub end: i64,
}

/// Replaces the file. After an error the original stays as it was.
pub fn to_landscape(env: &mut JNIEnv, path: &Path, codec: &Codec, turn: &Turn) -> Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let new = path.with_file_name(format!("New_{name}"));
    // Replacing only the start is faster, but the old start keeps its place in the file. So not when it is most of it.
    let mut done = false;
    if !codec.webm && turn.lead * 2 < turn.frames {
        let result = rewrite(env, path, &new, codec, turn, false);
        let result = result.and_then(|_| mp4::replace_start(path, &new, turn.lead));
        done = result.inspect_err(|e| log(&format!("Copying the whole video instead: {e}"))).is_ok();
    }
    let mut result = Ok(());
    if !done {
        result = rewrite(env, path, &new, codec, turn, true)
            .and_then(|_| fs::rename(&new, path).map_err(|e| e.to_string()));
    }
    let _ = fs::remove_file(&new);
    result
}

/// Copies sound up to a moment, so sound and picture stay close together in the file.
fn copy_audio(audio: &mut Option<(Reader, Track)>, until: i64) -> Result<()> {
    if let Some((reader, track)) = audio {
        while let Some(pts) = reader.pts().filter(|&pts| pts <= until) {
            track.copy(reader, pts)?;
            reader.advance();
        }
    }
    Ok(())
}

/// Writes the reshaped start to a new file, and with `whole` everything after it and the sound too.
fn rewrite(env: &mut JNIEnv, from: &Path, to: &Path, codec: &Codec, turn: &Turn, whole: bool) -> Result<()> {
    let mut video = Reader::open(from, "video/")?;
    let audio = if whole { Reader::open(from, "audio/").ok() } else { None };
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(to);
    let muxer = Arc::new(Muxer::new(file.map_err(|e| e.to_string())?, codec.webm, 1 + audio.is_some() as usize)?);
    let mut audio = match audio {
        Some(reader) => {
            let mut track = Track::new(muxer.clone());
            track.register(&reader.format)?;
            Some((reader, track))
        }
        None => None,
    };
    let mut out = Track::new(muxer.clone());
    // The later frames come from another encoder, so every key frame needs its own parameter sets.
    out.turned = Some(0);
    let shift = turn.start - video.pts().unwrap_or(0);

    let (encoder, window) = Encoder::fast_video(codec, turn.to)?;
    let painter = Painter::new(env, window, turn)?;
    let decoder = Encoder::decoder(&video.format, &painter.input, turn.from.fps)?;
    let (mut sent, mut progress) = (0, Instant::now());
    loop {
        while sent < turn.lead {
            // A frame at 0 would look like "no frame yet" to the painter.
            let pts = (video.pts().ok_or("The recording is shorter than expected")? + shift).max(1);
            if !decoder.queue(video.sample()?, pts, 0)? {
                break;
            }
            video.advance();
            sent += 1;
        }
        if sent == turn.lead && decoder.queue(&[], 0, 0)? {
            sent += 1;
        }
        match decoder.render(10_000)? {
            Output::Frame(pts) => {
                painter.draw(pts)?;
                progress = Instant::now();
            }
            Output::None if progress.elapsed() > Duration::from_secs(5) => return Err("The decoder stopped".into()),
            Output::None => {}
            Output::End => break,
        }
        encoder.drain(&mut out, 0, |ts| ts)?;
        if out.added() {
            copy_audio(&mut audio, out.last_pts)?;
        }
    }
    encoder.end_video();
    let mut waits = 0;
    while !encoder.drain(&mut out, 200_000, |ts| ts)? {
        waits += 1;
        if waits > 25 {
            return Err("The encoder stopped".into());
        }
    }
    if !out.added() {
        return Err("No frames before the turn".into());
    }

    if !whole {
        return muxer.stop();
    }
    while let Some(pts) = video.pts() {
        out.copy(&mut video, pts + shift)?;
        video.advance();
        copy_audio(&mut audio, pts + shift)?;
    }
    copy_audio(&mut audio, i64::MAX)?;
    if !codec.webm {
        out.extend_to(turn.end);
    }
    muxer.stop()
}

type Handle = *mut c_void;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(native: Handle) -> Handle;
    fn eglInitialize(display: Handle, major: *mut i32, minor: *mut i32) -> u32;
    fn eglChooseConfig(display: Handle, attributes: *const i32, configs: *mut Handle, size: i32, count: *mut i32) -> u32;
    fn eglCreateContext(display: Handle, config: Handle, share: Handle, attributes: *const i32) -> Handle;
    fn eglCreateWindowSurface(display: Handle, config: Handle, window: *mut ANativeWindow, attributes: *const i32)
    -> Handle;
    fn eglMakeCurrent(display: Handle, draw: Handle, read: Handle, context: Handle) -> u32;
    fn eglSwapBuffers(display: Handle, surface: Handle) -> u32;
    fn eglDestroySurface(display: Handle, surface: Handle) -> u32;
    fn eglDestroyContext(display: Handle, context: Handle) -> u32;
    fn eglGetProcAddress(name: *const c_char) -> Handle;
}

#[link(name = "GLESv2")]
unsafe extern "C" {
    fn glGenTextures(count: i32, textures: *mut u32);
    fn glTexParameteri(target: u32, name: u32, value: i32);
    fn glCreateShader(kind: u32) -> u32;
    fn glShaderSource(shader: u32, count: i32, source: *const *const c_char, length: *const i32);
    fn glCompileShader(shader: u32);
    fn glCreateProgram() -> u32;
    fn glAttachShader(program: u32, shader: u32);
    fn glBindAttribLocation(program: u32, index: u32, name: *const c_char);
    fn glLinkProgram(program: u32);
    fn glGetProgramiv(program: u32, name: u32, value: *mut i32);
    fn glUseProgram(program: u32);
    fn glGetUniformLocation(program: u32, name: *const c_char) -> i32;
    fn glUniform2f(location: i32, x: f32, y: f32);
    fn glUniformMatrix4fv(location: i32, count: i32, transpose: u8, value: *const f32);
    fn glVertexAttribPointer(index: u32, size: i32, kind: u32, normalized: u8, stride: i32, data: *const f32);
    fn glEnableVertexAttribArray(index: u32);
    fn glViewport(x: i32, y: i32, width: i32, height: i32);
    fn glClear(mask: u32);
    fn glDrawArrays(mode: u32, first: i32, count: i32);
}

const VERTEX: &CStr = c"attribute vec2 p; varying vec2 t; void main() { t = p; gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0); }";
/// Averages four points per pixel, because the picture gets less than half as wide and thin lines would flicker.
const FRAGMENT: &CStr = c"#extension GL_OES_EGL_image_external : require
precision highp float;
uniform samplerExternalOES s; uniform mat4 m; uniform vec2 d; varying vec2 t;
vec4 at(vec2 o) { return texture2D(s, (m * vec4(t + d * o, 0.0, 1.0)).xy); }
void main() { gl_FragColor = 0.25 * (at(vec2(1, 1)) + at(vec2(1, -1)) + at(vec2(-1, 1)) + at(vec2(-1, -1))); }";
static CORNERS: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// Draws decoded frames into the frame of an encoder.
struct Painter {
    display: Handle,
    context: Handle,
    surface: Handle,
    texture: *mut ASurfaceTexture,
    /// Where the decoder puts its frames.
    input: Window,
    matrix: i32,
    present: extern "C" fn(Handle, Handle, i64) -> u32,
    size: Video,
    /// Where the picture goes before and after the screen turned.
    places: [(i32, i32, i32, i32); 2],
    since: i64,
    distance: i32,
    _output: Window,
}

impl Painter {
    fn new(env: &mut JNIEnv, output: Window, turn: &Turn) -> Result<Painter> {
        // SAFETY: plain EGL and GL calls on this thread, with pointers that live for the whole call.
        unsafe {
            let display = eglGetDisplay(ptr::null_mut());
            eglInitialize(display, ptr::null_mut(), ptr::null_mut());
            // 8 bit colours, OpenGL ES 2, usable by a video encoder
            let wanted = [0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3040, 4, 0x3142, 1, 0x3038];
            let (mut config, mut count) = (ptr::null_mut(), 0);
            eglChooseConfig(display, wanted.as_ptr(), &mut config, 1, &mut count);
            let context = eglCreateContext(display, config, ptr::null_mut(), [0x3098, 2, 0x3038].as_ptr());
            let surface = eglCreateWindowSurface(display, config, output.0, [0x3038].as_ptr());
            let present = eglGetProcAddress(c"eglPresentationTimeANDROID".as_ptr());
            if present.is_null() || eglMakeCurrent(display, surface, surface, context) == 0 {
                return Err("No graphics context".into());
            }

            let program = glCreateProgram();
            for (kind, source) in [(0x8B31, VERTEX), (0x8B30, FRAGMENT)] {
                let shader = glCreateShader(kind);
                glShaderSource(shader, 1, &source.as_ptr(), ptr::null());
                glCompileShader(shader);
                glAttachShader(program, shader);
            }
            glBindAttribLocation(program, 0, c"p".as_ptr());
            glLinkProgram(program);
            let mut linked = 0;
            glGetProgramiv(program, 0x8B82, &mut linked);
            if linked == 0 {
                return Err("Shader failed".into());
            }
            glUseProgram(program);
            glVertexAttribPointer(0, 2, 0x1406, 0, 0, CORNERS.as_ptr());
            glEnableVertexAttribArray(0);

            let mut name = 0;
            glGenTextures(1, &mut name);
            let object = env
                .new_object("android/graphics/SurfaceTexture", "(I)V", &[(name as i32).into()])
                .map_err(|e| e.to_string())?;
            let texture = ASurfaceTexture_fromSurfaceTexture(env.get_raw().cast(), JObject::as_raw(&object).cast());
            for filter in [0x2800, 0x2801] {
                glTexParameteri(0x8D65, filter, 0x2601); // smooth scaling
            }
            Ok(Painter {
                display,
                context,
                surface,
                texture,
                input: Window(ASurfaceTexture_acquireANativeWindow(texture)),
                matrix: glGetUniformLocation(program, c"m".as_ptr()),
                present: std::mem::transmute::<Handle, extern "C" fn(Handle, Handle, i64) -> u32>(present),
                size: turn.to,
                places: [placement(turn.from, turn.to), enlarged(turn.from, turn.to)],
                since: turn.since,
                distance: glGetUniformLocation(program, c"d".as_ptr()),
                _output: output,
            })
        }
    }

    /// Waits for the frame the decoder has just released and passes it on.
    fn draw(&self, pts: i64) -> Result<()> {
        let started = Instant::now();
        // SAFETY: the context is current on this thread and all handles live as long as `self`.
        unsafe {
            loop {
                ASurfaceTexture_updateTexImage(self.texture);
                if ASurfaceTexture_getTimestamp(self.texture) == pts * 1000 {
                    break;
                }
                if started.elapsed() > Duration::from_secs(2) {
                    return Err("A decoded frame got lost".into());
                }
                thread::sleep(Duration::from_micros(500));
            }
            let mut matrix = [0f32; 16];
            ASurfaceTexture_getTransformMatrix(self.texture, matrix.as_mut_ptr());
            glUniformMatrix4fv(self.matrix, 1, 0, matrix.as_ptr());
            glViewport(0, 0, self.size.width, self.size.height);
            glClear(0x4000);
            let (x, y, width, height) = self.places[(pts >= self.since) as usize];
            glUniform2f(self.distance, 0.25 / width as f32, 0.25 / height as f32);
            glViewport(x, y, width, height);
            glDrawArrays(5, 0, 4);
            (self.present)(self.display, self.surface, pts * 1000);
            if eglSwapBuffers(self.display, self.surface) == 0 {
                return Err("Drawing failed".into());
            }
        }
        Ok(())
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        // SAFETY: nothing uses the handles after this.
        unsafe {
            ASurfaceTexture_release(self.texture);
            eglMakeCurrent(self.display, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            eglDestroySurface(self.display, self.surface);
            eglDestroyContext(self.display, self.context);
        }
    }
}
