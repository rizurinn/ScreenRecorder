# Screen Recorder

Android screen recorder with custom resolution and frame rate, several video codecs, microphone and device audio, and a Quick Settings tile. Needs Android 10 or newer.

## Structure

- `rust/`: the core. Encodes and mixes, writes the files, keeps settings and history. Built as `librecorder.so`.
  - `recorder.rs`: one recording, with a video and an audio thread
  - `media.rs`: wrappers over the NDK codecs, muxer and extractor
  - `reshape.rs`: makes the portrait start landscape when the phone was turned during a recording
  - `mp4.rs`: swaps that start inside the finished file, so the rest is not copied. Has unit tests
  - `clock.rs`, `audio.rs`, `settings.rs`: pure logic, with unit tests
  - `store.rs`: settings and history in the Android preferences and database
  - `lib.rs`: the functions Kotlin calls
- `app/src/main/java/dev/rizurinn/rustcorder/`: a thin Kotlin shell for what Android only offers there.
  - `Core.kt`: declares the Rust functions
  - `MainActivity.kt`, `SettingsActivity.kt`, `AboutActivity.kt`, `ui/QuickSettingsDialogActivity.kt`: the screens (Home, Settings, About, the Quick Settings dialog)
  - `Codecs.kt`: the codecs listed in Settings
  - `service/`: the foreground service and the Quick Settings tile
- The UI uses a fixed light/dark palette (`res/values/colors.xml`, `res/values-night/colors.xml`), not the wallpaper colors.

## Build

Needs the Android SDK with NDK 28.2.13676358, and Rust with the Android targets:

```
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
```

Open the project in Android Studio, or run `gradle :app:assembleDebug`. Gradle builds the Rust library itself, so `cargo` has to be on the `PATH`.

- Debug builds are signed with `debug.keystore` in the project folder (password `android`, alias `androiddebugkey`).
- Release builds are signed with the key in `KEYSTORE_PATH`, using `STORE_PASSWORD` and `KEY_PASSWORD`.

## Test

```
cd rust && cargo test
```
