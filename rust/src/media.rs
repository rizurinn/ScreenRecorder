//! Safe wrappers over the NDK encoder and muxer.

use crate::audio::{BLOCK, CHANNELS, RATE};
use crate::settings::{Codec, Video};
use ndk_sys::*;
use std::ffi::CStr;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::ptr;
use std::sync::{Arc, Condvar, Mutex};

pub type Result<T> = std::result::Result<T, String>;

const FLAG_CONFIG: u32 = 2;
const FLAG_EOS: u32 = 4;
const COLOR_FORMAT_SURFACE: i32 = 0x7F00_0789;
const AAC_LC: i32 = 2;

fn check(status: media_status_t, what: &str) -> Result<()> {
    if status == media_status_t::AMEDIA_OK { Ok(()) } else { Err(format!("{what} failed ({})", status.0)) }
}

struct Format(*mut AMediaFormat);

impl Format {
    fn new(mime: &CStr) -> Format {
        let format = Format(unsafe { AMediaFormat_new() });
        unsafe { AMediaFormat_setString(format.0, c"mime".as_ptr(), mime.as_ptr()) };
        format
    }

    fn int(self, key: &CStr, value: i32) -> Format {
        unsafe { AMediaFormat_setInt32(self.0, key.as_ptr(), value) };
        self
    }

    fn float(self, key: &CStr, value: f32) -> Format {
        unsafe { AMediaFormat_setFloat(self.0, key.as_ptr(), value) };
        self
    }
}

impl Drop for Format {
    fn drop(&mut self) {
        unsafe { AMediaFormat_delete(self.0) };
    }
}

/// The input surface of a video encoder.
pub struct Window(pub *mut ANativeWindow);

// SAFETY: ANativeWindow is reference counted and thread safe.
unsafe impl Send for Window {}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe { ANativeWindow_release(self.0) };
    }
}

pub struct Encoder(*mut AMediaCodec);

// SAFETY: AMediaCodec guards its own state, and every call here goes through it.
unsafe impl Send for Encoder {}
unsafe impl Sync for Encoder {}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe {
            AMediaCodec_stop(self.0);
            AMediaCodec_delete(self.0);
        }
    }
}

impl Encoder {
    fn configured(mime: &CStr, format: Format) -> Result<Encoder> {
        let codec = unsafe { AMediaCodec_createEncoderByType(mime.as_ptr()) };
        if codec.is_null() {
            return Err(format!("No encoder for {}", mime.to_string_lossy()));
        }
        let encoder = Encoder(codec);
        let flags = AMEDIACODEC_CONFIGURE_FLAG_ENCODE as u32;
        check(
            unsafe { AMediaCodec_configure(codec, format.0, ptr::null_mut(), ptr::null_mut(), flags) },
            "Encoder setup",
        )?;
        Ok(encoder)
    }

    fn start(&self) -> Result<()> {
        check(unsafe { AMediaCodec_start(self.0) }, "Encoder start")
    }

    pub fn video(codec: &Codec, v: Video) -> Result<(Encoder, Window)> {
        let format = Format::new(codec.mime)
            .int(c"width", v.width)
            .int(c"height", v.height)
            .int(c"color-format", COLOR_FORMAT_SURFACE)
            .int(c"bitrate", v.bitrate)
            .int(c"frame-rate", v.fps)
            .int(c"i-frame-interval", 1)
            // The display feeds frames at its own refresh rate, so the encoder has to cap them.
            .float(c"max-fps-to-encoder", v.fps as f32);
        let encoder = Encoder::configured(codec.mime, format)?;
        let mut window = ptr::null_mut();
        check(unsafe { AMediaCodec_createInputSurface(encoder.0, &mut window) }, "Encoder surface")?;
        let window = Window(window);
        encoder.start()?;
        Ok((encoder, window))
    }

    pub fn audio(webm: bool) -> Result<Encoder> {
        let mime = if webm { c"audio/opus" } else { c"audio/mp4a-latm" };
        let mut format = Format::new(mime)
            .int(c"sample-rate", RATE)
            .int(c"channel-count", CHANNELS as i32)
            .int(c"bitrate", 128_000)
            .int(c"max-input-size", (BLOCK * CHANNELS * 2) as i32);
        if !webm {
            format = format.int(c"aac-profile", AAC_LC);
        }
        let encoder = Encoder::configured(mime, format)?;
        encoder.start()?;
        Ok(encoder)
    }

    pub fn end_video(&self) {
        unsafe { AMediaCodec_signalEndOfInputStream(self.0) };
    }

    /// Queues samples. Returns false when the encoder has no free buffer yet. No samples means end of stream.
    pub fn queue(&self, samples: &[i16], pts: i64) -> Result<bool> {
        unsafe {
            let index = AMediaCodec_dequeueInputBuffer(self.0, 10_000);
            if index == AMEDIACODEC_INFO_TRY_AGAIN_LATER as isize {
                return Ok(false);
            }
            if index < 0 {
                return Err(format!("Audio encoder input failed ({index})"));
            }
            let mut capacity = 0;
            let buffer = AMediaCodec_getInputBuffer(self.0, index as usize, &mut capacity);
            let bytes = size_of_val(samples);
            if buffer.is_null() || capacity < bytes {
                return Err("Audio encoder buffer is too small".into());
            }
            ptr::copy_nonoverlapping(samples.as_ptr().cast(), buffer, bytes);
            let flags = if samples.is_empty() { FLAG_EOS } else { 0 };
            check(
                AMediaCodec_queueInputBuffer(self.0, index as usize, 0, bytes as _, pts as u64, flags),
                "Audio encoder input",
            )?;
        }
        Ok(true)
    }

    /// Moves encoded samples to the muxer until none is ready within the timeout. Returns true at end of stream.
    pub fn drain(&self, out: &mut Track, timeout_us: i64, map: impl Fn(i64) -> i64) -> Result<bool> {
        loop {
            let mut info: AMediaCodecBufferInfo = unsafe { std::mem::zeroed() };
            let index = unsafe { AMediaCodec_dequeueOutputBuffer(self.0, &mut info, timeout_us) };
            if index >= 0 {
                let mut capacity = 0;
                let data = unsafe { AMediaCodec_getOutputBuffer(self.0, index as usize, &mut capacity) };
                let eos = info.flags & FLAG_EOS != 0;
                // The muxer takes the codec configuration from the format instead.
                let result = if info.size > 0 && info.flags & FLAG_CONFIG == 0 && !data.is_null() {
                    info.presentationTimeUs = map(info.presentationTimeUs);
                    out.write(data, info)
                } else {
                    Ok(())
                };
                unsafe { AMediaCodec_releaseOutputBuffer(self.0, index as usize, false) };
                result?;
                if eos {
                    return Ok(true);
                }
            } else if index == AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED as isize {
                out.add(&Format(unsafe { AMediaCodec_getOutputFormat(self.0) }))?;
            } else if index == AMEDIACODEC_INFO_TRY_AGAIN_LATER as isize {
                return Ok(false);
            } else if index != AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED as isize {
                return Err(format!("Encoder output failed ({index})"));
            }
        }
    }
}

struct MuxerState {
    /// Tracks that still have to be added or given up before the muxer can start.
    missing: usize,
    added: usize,
    started: bool,
}

pub struct Muxer {
    raw: *mut AMediaMuxer,
    state: Mutex<MuxerState>,
    ready: Condvar,
    _file: File,
}

// SAFETY: AMediaMuxer locks internally, and `state` orders the calls that must not overlap.
unsafe impl Send for Muxer {}
unsafe impl Sync for Muxer {}

impl Drop for Muxer {
    fn drop(&mut self) {
        unsafe { AMediaMuxer_delete(self.raw) };
    }
}

impl Muxer {
    pub fn new(file: File, webm: bool, tracks: usize) -> Result<Muxer> {
        let format = if webm {
            OutputFormat::AMEDIAMUXER_OUTPUT_FORMAT_WEBM
        } else {
            OutputFormat::AMEDIAMUXER_OUTPUT_FORMAT_MPEG_4
        };
        let raw = unsafe { AMediaMuxer_new(file.as_raw_fd(), format) };
        if raw.is_null() {
            return Err("Could not create the output file".into());
        }
        let state = MuxerState { missing: tracks, added: 0, started: false };
        Ok(Muxer { raw, state: Mutex::new(state), ready: Condvar::new(), _file: file })
    }

    /// Settles one track. The muxer starts once every track is settled.
    fn settle(&self, state: &mut MuxerState) -> Result<()> {
        state.missing -= 1;
        let mut result = Ok(());
        if state.missing == 0 && state.added > 0 {
            result = check(unsafe { AMediaMuxer_start(self.raw) }, "Muxer start");
            state.started = result.is_ok();
        }
        self.ready.notify_all();
        result
    }

    /// Finishes the file. Fails when nothing was recorded.
    pub fn stop(&self) -> Result<()> {
        if !self.state.lock().unwrap().started {
            return Err("Nothing was recorded".into());
        }
        check(unsafe { AMediaMuxer_stop(self.raw) }, "Saving the file")
    }
}

/// One muxer track. Dropping it before a format arrived lets the other track continue alone.
pub struct Track {
    muxer: Arc<Muxer>,
    index: Option<usize>,
    last_pts: i64,
}

impl Track {
    pub fn new(muxer: Arc<Muxer>) -> Track {
        Track { muxer, index: None, last_pts: -1 }
    }

    pub fn added(&self) -> bool {
        self.index.is_some()
    }

    fn add(&mut self, format: &Format) -> Result<()> {
        if self.added() {
            return Ok(());
        }
        let mut state = self.muxer.state.lock().unwrap();
        let index = unsafe { AMediaMuxer_addTrack(self.muxer.raw, format.0) };
        if index < 0 {
            return Err(format!("The file format does not support this codec ({index})"));
        }
        self.index = Some(index as usize);
        state.added += 1;
        self.muxer.settle(&mut state)?;
        while state.missing > 0 {
            state = self.muxer.ready.wait(state).unwrap();
        }
        if state.started { Ok(()) } else { Err("Muxer did not start".into()) }
    }

    fn write(&mut self, data: *const u8, mut info: AMediaCodecBufferInfo) -> Result<()> {
        let index = self.index.ok_or("Sample before format")?;
        // Frames captured around a pause can map to the same moment. The muxer needs rising times.
        info.presentationTimeUs = info.presentationTimeUs.max(self.last_pts + 1);
        self.last_pts = info.presentationTimeUs;
        check(unsafe { AMediaMuxer_writeSampleData(self.muxer.raw, index, data, &info) }, "Writing the file")
    }

    /// Holds the last frame until `pts`. A static screen delivers no new frames.
    pub fn extend_to(&mut self, pts: i64) {
        if self.added() {
            let info = AMediaCodecBufferInfo { offset: 0, size: 0, presentationTimeUs: pts, flags: FLAG_EOS };
            let _ = self.write([0u8].as_ptr(), info);
        }
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        if !self.added() {
            let _ = self.muxer.settle(&mut self.muxer.state.lock().unwrap());
        }
    }
}
