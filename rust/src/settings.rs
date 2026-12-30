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

/// Turns the size to match the screen, caps it to the screen and aligns it to 16, which many hardware encoders need.
pub fn fit(v: Video, screen_w: i32, screen_h: i32) -> Video {
    let (mut w, mut h) = (v.width, v.height);
    if (w < h) != (screen_w < screen_h) {
        (w, h) = (h, w);
    }
    if w <= 0 || h <= 0 || w > screen_w || h > screen_h {
        (w, h) = (screen_w, screen_h);
    }
    let align = |x: i32, min: i32| if x >= 16 { x / 16 * 16 } else { min };
    Video { width: align(w, 320), height: align(h, 480), fps: v.fps.max(1), bitrate: v.bitrate }
}

/// Settings most encoders accept, used when the requested ones are refused.
pub fn fallback(screen_w: i32, screen_h: i32) -> Video {
    let short = screen_w.min(screen_h).max(1);
    let scale = |x: i32| x * short.min(720) / short;
    let video = Video { width: scale(screen_w), height: scale(screen_h), fps: 24, bitrate: 2_500_000 };
    fit(video, screen_w, screen_h)
}

/// Opens the encoder with the first settings it accepts, giving up as little as possible.
/// Many phone encoders stop at 1920 on the long side, which is less than a tall 1080p screen has.
pub fn select_video<T>(
    requested: Video, screen_w: i32, screen_h: i32, mut open: impl FnMut(Video) -> Result<T, String>,
) -> Result<(Video, T), String> {
    let full = fit(requested, screen_w, screen_h);
    let long = full.width.max(full.height);
    let shrink = |x: i32| if long > 1920 { (x as f64 * 120.0 / long as f64).round() as i32 * 16 } else { x };
    let full_hd = Video { width: shrink(full.width), height: shrink(full.height), ..full };
    let last = fallback(screen_w, screen_h);
    let hd = Video { fps: full.fps, bitrate: full.bitrate, ..last };

    let options = [full, full_hd, hd].into_iter().flat_map(|v| [v, Video { fps: v.fps.min(30), ..v }]).chain([last]);
    let mut refused = Vec::new();
    let mut error = String::new();
    for video in options {
        if refused.contains(&video) {
            continue;
        }
        match open(video) {
            Ok(encoder) => return Ok((video, encoder)),
            Err(e) => error = e,
        }
        refused.push(video);
    }
    Err(error)
}

/// Where a portrait picture goes in a landscape frame: centred with black sides, as x, y, width and height.
pub fn placement(from: Video, to: Video) -> (i32, i32, i32, i32) {
    let width = (to.height * from.width / from.height).min(to.width);
    ((to.width - width) / 2, 0, width, to.height)
}

/// The same for a landscape picture inside a portrait one: enlarged until it fills the frame, without the bars.
pub fn enlarged(from: Video, to: Video) -> (i32, i32, i32, i32) {
    let height = to.width * from.height / from.width;
    (0, (to.height - height) / 2, to.width, height)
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
    fn size_follows_the_screen_orientation() {
        let size = |width, height, w, h| (fit(Video { width, height, ..V }, w, h).width, fit(Video { width, height, ..V }, w, h).height);
        assert_eq!(size(480, 1072, 2400, 1080), (1072, 480));
        assert_eq!(size(720, 1600, 2400, 1080), (1600, 720));
        assert_eq!(size(1920, 864, 1080, 2400), (864, 1920));
        assert_eq!(size(1072, 2400, 2400, 1080), (2400, 1072));
        assert_eq!(size(720, 720, 1080, 2400), (720, 720));
    }

    #[test]
    fn portrait_is_centred_in_landscape() {
        let v = |width, height| Video { width, height, ..V };
        assert_eq!(placement(v(864, 1920), v(1920, 864)), (766, 0, 388, 864));
        assert_eq!(placement(v(720, 1280), v(1280, 720)), (437, 0, 405, 720));
        assert_eq!(enlarged(v(864, 1920), v(1920, 864)), (0, -1701, 1920, 4266));
    }

    #[test]
    fn tries_each_setting_once() {
        let mut tried = Vec::new();
        let requested = Video { width: 720, height: 1600, ..V };
        let _ = select_video::<()>(requested, 1080, 2400, |v| {
            tried.push((v.width, v.height, v.fps));
            Err(String::new())
        });
        assert_eq!(tried, [(720, 1600, 60), (720, 1600, 30), (720, 1600, 24)]);
    }

    /// The first settings that an encoder with this rule accepts, for 1080p at 60 FPS on a 1080x2400 screen.
    fn selected(accepts: impl Fn(Video) -> bool) -> Result<Video, String> {
        let open = |v| if accepts(v) { Ok(()) } else { Err("refused".to_owned()) };
        select_video(Video { height: 2400, ..V }, 1080, 2400, open).map(|(v, ())| v)
    }

    #[test]
    fn refused_settings_give_way_step_by_step() {
        let size = |width, height, fps| Ok(Video { width, height, fps, ..V });
        assert_eq!(selected(|_| true), size(1072, 2400, 60));
        assert_eq!(selected(|v| v.fps <= 30), size(1072, 2400, 30));
        assert_eq!(selected(|v| v.height <= 1920), size(864, 1920, 60));
        assert_eq!(selected(|v| v.height <= 1920 && v.fps <= 30), size(864, 1920, 30));
        assert_eq!(selected(|v| v.width <= 720), size(720, 1600, 60));
        assert_eq!(selected(|v| v.fps <= 24), Ok(fallback(1080, 2400)));
        assert_eq!(selected(|_| false), Err("refused".to_owned()));
    }

    #[test]
    fn fallback_keeps_the_aspect() {
        assert_eq!(fallback(1080, 2340), Video { width: 720, height: 1552, fps: 24, bitrate: 2_500_000 });
        assert_eq!((fallback(2400, 1080).width, fallback(2400, 1080).height), (1600, 720));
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
