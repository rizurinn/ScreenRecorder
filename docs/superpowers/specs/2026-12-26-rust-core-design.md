# Rust core rewrite: design

Status: approved in conversation on 2026-12-26.

## Intent

Make the screen recorder use less RAM and be lighter, with the same functions. Rust is the requested means.

## Goals

- The recording pipeline, settings rules and history logic live in Rust.
- Kotlin keeps only what Android requires as classes: activities, service, tile, permissions, notification, `AudioRecord` and `VirtualDisplay` creation.
- No Compose, Room, lifecycle or coroutines.
- Existing settings (`screen_recorder_prefs`), history (`screen_recorder_database`) and the placed Quick Settings tile survive an upgrade.
- RAM and APK size are measured for the old and new versions on the emulator.

## Non-goals

- Pixel-identical UI. The look stays close: same sections, texts and Monet colors.
- New features.

## Constraints

- `minSdk` is 29 (chosen by the user).
- Component class names and the application ID stay unchanged.
- Activity, Service and TileService must be Java/Kotlin classes. Playback capture has no NDK API.

## Approaches

1. **Rust core with a thin Kotlin shell and Android Views** (picked). Most of the RAM saving, plus control over recording and muxing.
2. Kotlin only, with Compose and Room removed. Cheaper, probably most of the RAM saving, but not the Rust rewrite the user asked for.
3. Rust UI (egui or Slint). Still needs the Kotlin shell. A GL context adds RAM, and system accessibility and Monet are lost.

## How it works

- **Video:** Rust opens an `AMediaCodec` surface encoder. Kotlin points the `VirtualDisplay` at that surface. If the requested size is refused, Rust retries at 720 wide, 24 FPS, 2.5 Mbps, as today.
- **Audio:** Kotlin creates and starts the `AudioRecord` objects. A Rust thread reads them, mixes to 48 kHz stereo and encodes. MP4 uses AAC, WebM uses Opus.
- **Merge:** both tracks go into one `AMediaMuxer` while recording. No temporary WAV and no second pass. Split mode writes a WAV directly.
- **Pause:** Kotlin detaches the display surface. Rust subtracts paused time from every timestamp and discards audio, so both tracks share one clock.
- **Storage:** Rust calls the platform `SharedPreferences` and `SQLiteDatabase` through JNI, on the same files as today. Bundling SQLite in the library would make the APK heavier.

## Bugs fixed on the way

- Audio kept recording during pause.
- VP8 with audio could not be merged.
- The service did not declare the `microphone` type when it started, so the microphone could go silent in the background.
