//! Safe wrappers over the NDK encoder and muxer.

use crate::audio::{BLOCK, CHANNELS, RATE};
use crate::settings::{Codec, Video};
use ndk_sys::*;
use std::ffi::CStr;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::ptr;
use std::sync::{Arc, Condvar, Mutex};

pub type Result<T> = std::result::Result<T, String>;

const FLAG_KEY: u32 = 1;
const FLAG_CONFIG: u32 = 2;
const FLAG_EOS: u32 = 4;
const COLOR_FORMAT_SURFACE: i32 = 0x7F00_0789;
const AAC_LC: i32 = 2;
/// Asks a codec for all it can do.
const FULL_SPEED: i32 = i16::MAX as i32;

fn check(status: media_status_t, what: &str) -> Result<()> {
    if status == media_status_t::AMEDIA_OK { Ok(()) } else { Err(format!("{what} failed ({})", status.0)) }
}

pub struct Format(*mut AMediaFormat);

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
        Encoder::video_at(codec, v, None)
    }

    /// For work that does not have to keep pace with the screen. By default codecs save power and run at the frame rate.
    pub fn fast_video(codec: &Codec, v: Video) -> Result<(Encoder, Window)> {
        Encoder::video_at(codec, v, Some(FULL_SPEED)).or_else(|_| Encoder::video(codec, v))
    }

    fn video_at(codec: &Codec, v: Video, rate: Option<i32>) -> Result<(Encoder, Window)> {
        let mut format = Format::new(codec.mime)
            .int(c"width", v.width)
            .int(c"height", v.height)
            .int(c"color-format", COLOR_FORMAT_SURFACE)
            .int(c"bitrate", v.bitrate)
            .int(c"frame-rate", v.fps)
            .int(c"i-frame-interval", 1)
            // The display feeds frames at its own refresh rate, so the encoder has to cap them.
            .float(c"max-fps-to-encoder", v.fps as f32);
        if let Some(rate) = rate {
            format = format.int(c"operating-rate", rate).int(c"priority", 1);
        }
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

    /// A fast decoder that shows its frames on a window.
    pub fn decoder(format: &Format, window: &Window, fps: i32) -> Result<Encoder> {
        // Some phones refuse a rate that is higher than they can reach.
        Encoder::decoder_at(format, window, FULL_SPEED).or_else(|_| Encoder::decoder_at(format, window, fps))
    }

    fn decoder_at(format: &Format, window: &Window, rate: i32) -> Result<Encoder> {
        unsafe { AMediaFormat_setInt32(format.0, c"operating-rate".as_ptr(), rate) };
        let mut mime = ptr::null();
        let codec = unsafe {
            AMediaFormat_getString(format.0, c"mime".as_ptr(), &mut mime);
            if mime.is_null() { ptr::null_mut() } else { AMediaCodec_createDecoderByType(mime) }
        };
        if codec.is_null() {
            return Err("No decoder for the recording".into());
        }
        let decoder = Encoder(codec);
        check(unsafe { AMediaCodec_configure(codec, format.0, window.0, ptr::null_mut(), 0) }, "Decoder setup")?;
        decoder.start()?;
        Ok(decoder)
    }

    /// Shows the next decoded frame.
    pub fn render(&self, timeout_us: i64) -> Result<Output> {
        let mut info: AMediaCodecBufferInfo = unsafe { std::mem::zeroed() };
        let index = unsafe { AMediaCodec_dequeueOutputBuffer(self.0, &mut info, timeout_us) };
        if index < 0 {
            let known = [
                AMEDIACODEC_INFO_TRY_AGAIN_LATER,
                AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED,
                AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED,
            ];
            let harmless = known.iter().any(|&k| k as isize == index);
            return if harmless { Ok(Output::None) } else { Err(format!("Decoder output failed ({index})")) };
        }
        let end = info.flags & FLAG_EOS != 0;
        unsafe { AMediaCodec_releaseOutputBuffer(self.0, index as usize, !end) };
        Ok(if end { Output::End } else { Output::Frame(info.presentationTimeUs) })
    }

    pub fn end_video(&self) {
        unsafe { AMediaCodec_signalEndOfInputStream(self.0) };
    }

    /// Queues data. Returns false when the codec has no free buffer yet. No data means end of stream.
    pub fn queue(&self, data: &[u8], pts: i64, timeout_us: i64) -> Result<bool> {
        unsafe {
            let index = AMediaCodec_dequeueInputBuffer(self.0, timeout_us);
            if index == AMEDIACODEC_INFO_TRY_AGAIN_LATER as isize {
                return Ok(false);
            }
            if index < 0 {
                return Err(format!("Codec input failed ({index})"));
            }
            let mut capacity = 0;
            let buffer = AMediaCodec_getInputBuffer(self.0, index as usize, &mut capacity);
            if buffer.is_null() || capacity < data.len() {
                return Err("Codec buffer is too small".into());
            }
            ptr::copy_nonoverlapping(data.as_ptr(), buffer, data.len());
            let flags = if data.is_empty() { FLAG_EOS } else { 0 };
            check(
                AMediaCodec_queueInputBuffer(self.0, index as usize, 0, data.len() as _, pts as u64, flags),
                "Codec input",
            )?;
        }
        Ok(true)
    }

    /// Moves encoded samples to the muxer until none is ready within the timeout. Returns true at end of stream.
    pub fn drain(&self, out: &mut Track, timeout_us: i64, mut map: impl FnMut(i64) -> i64) -> Result<bool> {
        loop {
            let mut info: AMediaCodecBufferInfo = unsafe { std::mem::zeroed() };
            let index = unsafe { AMediaCodec_dequeueOutputBuffer(self.0, &mut info, timeout_us) };
            if index >= 0 {
                let mut capacity = 0;
                let data = unsafe { AMediaCodec_getOutputBuffer(self.0, index as usize, &mut capacity) };
                let eos = info.flags & FLAG_EOS != 0;
                let result = if info.size <= 0 || data.is_null() {
                    Ok(())
                } else if info.flags & FLAG_CONFIG != 0 {
                    // SAFETY: the codec owns `size` bytes at `offset` until the buffer is released.
                    out.set_config(unsafe {
                        std::slice::from_raw_parts(data.add(info.offset as usize), info.size as usize)
                    });
                    Ok(())
                } else {
                    info.presentationTimeUs = map(info.presentationTimeUs);
                    out.write(data, info)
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

pub enum Output {
    None,
    Frame(i64),
    End,
}

/// Reads the samples of one track of a file.
pub struct Reader {
    raw: *mut AMediaExtractor,
    pub format: Format,
    buffer: Vec<u8>,
    _file: File,
}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { AMediaExtractor_delete(self.raw) };
    }
}

impl Reader {
    /// Selects the first track whose type starts with `kind`.
    pub fn open(path: &Path, kind: &str) -> Result<Reader> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let length = file.metadata().map_err(|e| e.to_string())?.len();
        let raw = unsafe { AMediaExtractor_new() };
        let mut reader = Reader { raw, format: Format(unsafe { AMediaFormat_new() }), buffer: Vec::new(), _file: file };
        let fd = reader._file.as_raw_fd();
        check(unsafe { AMediaExtractor_setDataSourceFd(raw, fd, 0, length as _) }, "Reading the recording")?;
        for i in 0..unsafe { AMediaExtractor_getTrackCount(raw) } {
            reader.format = Format(unsafe { AMediaExtractor_getTrackFormat(raw, i) });
            let mut mime = ptr::null();
            let found = unsafe { AMediaFormat_getString(reader.format.0, c"mime".as_ptr(), &mut mime) };
            if found && unsafe { CStr::from_ptr(mime) }.to_string_lossy().starts_with(kind) {
                check(unsafe { AMediaExtractor_selectTrack(raw, i) }, "Reading the recording")?;
                return Ok(reader);
            }
        }
        Err(format!("No {kind} track"))
    }

    /// Time of the current sample, or none at the end.
    pub fn pts(&self) -> Option<i64> {
        Some(unsafe { AMediaExtractor_getSampleTime(self.raw) }).filter(|&pts| pts >= 0)
    }

    pub fn sample(&mut self) -> Result<&[u8]> {
        let size = unsafe { AMediaExtractor_getSampleSize(self.raw) }.max(0) as usize;
        if self.buffer.len() < size {
            self.buffer.resize(size, 0);
        }
        let read = unsafe { AMediaExtractor_readSampleData(self.raw, self.buffer.as_mut_ptr(), self.buffer.len()) };
        if read <= 0 { Err("Reading the recording failed".into()) } else { Ok(&self.buffer[..read as usize]) }
    }

    pub fn advance(&mut self) {
        unsafe { AMediaExtractor_advance(self.raw) };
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
    pub first_pts: i64,
    pub last_pts: i64,
    pub frames: usize,
    /// Frames before the current encoder took over from another one.
    pub turned: Option<usize>,
    /// H.264 and H.265 parameter sets of an encoder that took over. The file only holds those of the first one.
    config: Vec<u8>,
}

impl Track {
    pub fn new(muxer: Arc<Muxer>) -> Track {
        Track { muxer, index: None, first_pts: -1, last_pts: -1, frames: 0, turned: None, config: Vec::new() }
    }

    pub fn added(&self) -> bool {
        self.index.is_some()
    }

    /// Adds the track without waiting for the other one.
    pub fn register(&mut self, format: &Format) -> Result<()> {
        let mut state = self.muxer.state.lock().unwrap();
        let index = unsafe { AMediaMuxer_addTrack(self.muxer.raw, format.0) };
        if index < 0 {
            return Err(format!("The file format does not support this codec ({index})"));
        }
        self.index = Some(index as usize);
        state.added += 1;
        self.muxer.settle(&mut state)
    }

    fn add(&mut self, format: &Format) -> Result<()> {
        if self.added() {
            return Ok(());
        }
        self.register(format)?;
        let mut state = self.muxer.state.lock().unwrap();
        while state.missing > 0 {
            state = self.muxer.ready.wait(state).unwrap();
        }
        if state.started { Ok(()) } else { Err("Muxer did not start".into()) }
    }

    fn set_config(&mut self, config: &[u8]) {
        // Only parameter sets start like this. Other codecs repeat what matters in their key frames themselves.
        if self.turned.is_some() && config.starts_with(&[0, 0, 0, 1]) {
            self.config = config.to_vec();
        }
    }

    fn write(&mut self, mut data: *const u8, mut info: AMediaCodecBufferInfo) -> Result<()> {
        let index = self.index.ok_or("Sample before format")?;
        // Frames captured around a pause can map to the same moment. The muxer needs rising times.
        info.presentationTimeUs = info.presentationTimeUs.max(self.last_pts + 1);
        self.last_pts = info.presentationTimeUs;
        if self.frames == 0 {
            self.first_pts = self.last_pts;
        }
        self.frames += 1;
        let frame;
        if info.flags & FLAG_KEY != 0 && !self.config.is_empty() {
            // SAFETY: `write` gets a buffer with `size` bytes at `offset`.
            let sample = unsafe { std::slice::from_raw_parts(data.add(info.offset as usize), info.size as usize) };
            frame = [&self.config, sample].concat();
            data = frame.as_ptr();
            info.offset = 0;
            info.size = frame.len() as i32;
        }
        check(unsafe { AMediaMuxer_writeSampleData(self.muxer.raw, index, data, &info) }, "Writing the file")
    }

    /// Copies the current sample of a file.
    pub fn copy(&mut self, reader: &mut Reader, pts: i64) -> Result<()> {
        let flags = unsafe { AMediaExtractor_getSampleFlags(reader.raw) } & FLAG_KEY;
        let data = reader.sample()?;
        let info = AMediaCodecBufferInfo { offset: 0, size: data.len() as i32, presentationTimeUs: pts, flags };
        self.write(data.as_ptr(), info)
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
