package dev.rizurinn.rustcorder

/** A video codec offered in Settings. [name] is stored in the settings and known to the Rust library. */
internal class Codec(val name: String, val decode: String, val encode: String, val description: String)

internal val CODECS = arrayOf(
    Codec("H.264 / AVC", "HW", "HW", "Highly compatible, hardware accelerated."),
    Codec("H.265 / HEVC", "HW", "HW", "Modern efficient format, smaller file."),
    Codec("VP9", "HW", "SW", "High compression, software encoded."),
    Codec("VP8", "SW", "SW", "WebM format target, lightweight."),
    Codec("AV1", "SW", "SW", "Next-gen compression, software based."),
    Codec("MPEG-4 Visual", "SW", "SW", "Legacy video standard, software."),
    Codec("H.263", "SW", "SW", "Vintage 3GP standard, software."),
    Codec("WMV", "SW", "—", "Windows Media Video decoder only."),
)
