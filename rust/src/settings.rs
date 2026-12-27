use std::ffi::CStr;

pub const DEFAULT_CODEC: &str = "H.264 / AVC";

pub struct Codec {
    pub mime: &'static CStr,
    /// WebM output with Opus audio. Otherwise MP4 with AAC.
    pub webm: bool,
}

impl Codec {
    pub fn from_name(name: &str) -> Codec {
        let (mime, webm) = match name {
            "H.265 / HEVC" => (c"video/hevc", false),
            "VP8" => (c"video/x-vnd.on2.vp8", true),
            "VP9" => (c"video/x-vnd.on2.vp9", true),
            // Android's WebM writer has no AV1. Its MP4 writer has it since Android 14.
            "AV1" => (c"video/av01", false),
            "MPEG-4 Visual" => (c"video/mp4v-es", false),
            "H.263" => (c"video/3gpp", false),
            _ => (c"video/avc", false),
        };
        Codec { mime, webm }
    }

    pub fn extension(&self) -> &'static str {
        if self.webm { "webm" } else { "mp4" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Video {
    pub width: i32,
    pub height: i32,
    pub fps: i32,
    pub bitrate: i32,
}

/// Preset height for a width on this screen, rounded to a multiple of 16.
pub fn preset_height(width: i32, aspect: f64) -> i32 {
    (width as f64 * aspect / 16.0).round() as i32 * 16
}

/// Caps the size to the screen and aligns it to 16, which many hardware encoders need.
pub fn fit(v: Video, screen_w: i32, screen_h: i32) -> Video {
    let (mut w, mut h) = (v.width, v.height);
    if w <= 0 || h <= 0 || w > screen_w || h > screen_h {
        (w, h) = (screen_w, screen_h);
    }
    let align = |x: i32, min: i32| if x >= 16 { x / 16 * 16 } else { min };
    Video { width: align(w, 320), height: align(h, 480), fps: v.fps.max(1), bitrate: v.bitrate }
}

/// Settings most encoders accept, used when the requested ones are refused.
pub fn fallback(screen_w: i32, screen_h: i32) -> Video {
    let wanted = Video { width: 720, height: 0, fps: 24, bitrate: 2_500_000 };
    let width = screen_w.min(720);
    fit(Video { width, height: width * screen_h / screen_w.max(1), ..wanted }, screen_w, screen_h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: Video = Video { width: 1080, height: 2336, fps: 60, bitrate: 8_000_000 };

    #[test]
    fn fits_the_screen() {
        let size = |v: Video| (v.width, v.height);
        assert_eq!(size(fit(V, 1080, 2340)), (1072, 2336));
        assert_eq!(size(fit(V, 720, 1280)), (720, 1280));
        assert_eq!(size(fit(Video { width: 0, ..V }, 1080, 2340)), (1072, 2336));
        assert_eq!(size(fit(Video { width: 7, height: 7, ..V }, 1080, 2340)), (320, 480));
        assert_eq!(fit(Video { fps: 0, ..V }, 1080, 2340).fps, 1);
    }

    #[test]
    fn fallback_keeps_the_aspect() {
        assert_eq!(fallback(1080, 2340), Video { width: 720, height: 1552, fps: 24, bitrate: 2_500_000 });
        assert_eq!((fallback(2340, 1080).width, fallback(2340, 1080).height), (720, 320));
        assert_eq!(fallback(480, 800).width, 480);
    }

    #[test]
    fn presets_and_codecs() {
        assert_eq!(preset_height(1080, 2340.0 / 1080.0), 2336);
        assert_eq!(preset_height(720, 16.0 / 9.0), 1280);
        assert_eq!(Codec::from_name("VP9").extension(), "webm");
        assert_eq!(Codec::from_name("nonsense").mime, Codec::from_name(DEFAULT_CODEC).mime);
    }
}
