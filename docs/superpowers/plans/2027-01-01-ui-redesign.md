# UI redesign Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give the app the look of the reference screenshots: Home, a separate Settings page, a new About page, and a restyled Quick Settings dialog.

**Architecture:** Plain Android Views. A fixed light/dark palette and shared styles/drawables make the look; settings code moves out of `MainActivity` into a new `SettingsActivity`; `AboutActivity` is new and read-only. The Rust core, the service and the tile are untouched.

**Tech Stack:** Kotlin, framework `Activity`/`ListView`, XML resources. No Compose, AppCompat or Material.

**Spec:** `docs/superpowers/specs/2027-01-01-ui-redesign-design.md` (style images in `docs/superpowers/specs/2027-01-01-ui-redesign-refs/`).

## Global Constraints

- `minSdk` 29; plain `android.app.Activity`; no new dependencies.
- No change to `rust/`, `ScreenRecordService`, `ScreenRecordTileService`, manifest permissions, stored settings or history.
- Component class names and application ID stay; `MainActivity` stays the launcher (`singleTop`).
- Fixed palette, Monet dropped. Light: background `#F5F6F8`, card `#FFFFFF`, text `#111318`, secondary `#6B7280`, accent `#4C7DFF`, divider `#E6E8EC`. Dark: background `#0F1115`, card `#1B1E24`, text `#ECEEF2`, secondary `#9AA1AD`, accent `#7FA2FF`. Record/stop red `#E5484D` (dark `#FF8A8E`).
- Cards radius 20dp, pill chips radius 20dp, round buttons. Page title 28sp medium, row title 16sp, row subtitle 13sp, group label 13sp. Touch targets at least 48dp. No blur.
- UI texts stay English. Recording rows keep three icon buttons (play, share, delete).
- The `chips()` helper and `findChip` keep working; existing view IDs used by Kotlin keep their names.
- Settings are locked (disabled, dimmed, banner shown) whenever state is not `IDLE`.

## Review Focus

The repo has no Android test setup and this machine has no SDK, so these are checked by the manual steps inside the owning task.

1. Settings changed on the Settings page, then Home start: Home must use the new values (audio permission check reads `settings.audio`). Owned by Task 4.
2. Settings or About opened while recording or processing: controls locked, and stop/pause still reachable from Home. Owned by Task 2.
3. Custom width/height/FPS field emptied or non-numeric: falls back as today (`1080`/`1920`/`30`), app does not crash. Owned by Task 2.
4. Font scale 200% and a 360dp-wide screen: no clipped chips, titles or recording rows; long recording names ellipsize. Owned by Tasks 2 and 4.
5. Rotation and dark/light switch mid-recording: timer and controls correct after recreation. Owned by Task 4.

---

### Task 1: Theme foundation

**Files:**
- Modify: `app/src/main/res/values/colors.xml`, `values-night/colors.xml`, `values/themes.xml`
- Delete: `values-v31/colors.xml`, `values-night-v31/colors.xml`
- Modify: `drawable/card.xml`, `drawable/chip.xml`, `drawable/button.xml`, `color/chip_text.xml`
- Create: `drawable/fab.xml`, `drawable/header_gradient.xml`, `drawable/ic_settings.xml`, `drawable/ic_info.xml`, `drawable/ic_back.xml`, `drawable/ic_chevron.xml`, `drawable/ic_add_record.xml`

**Interfaces:**
- Produces colors: `primary`, `on_primary`, `selected`, `on_selected`, `surface`, `card`, `on_surface`, `on_surface_variant`, `outline`, `divider`, `error`, `on_error`, `error_container`, `on_error_container`, `accent_tint` (accent at ~15% alpha). The existing names stay so old layouts still build.
- Produces styles: `PageTitle`, `GroupLabel`, `RowTitle`, `RowSubtitle`, `Card` (radius 20dp, margin 16dp horizontal, 8dp bottom), `Row` (min height 56dp, horizontal padding 16dp, vertical center), `Chip` (pill), plus the existing `Title`, `Body`, `Header`, `ChipRow`, `Action`, `IconAction`.
- Produces drawables: `fab` (oval `primary`), `header_gradient` (top-to-bottom `accent_tint` to `surface`), icons listed above (24dp vectors, `?` tint set by users).

- [ ] **Step 1:** Replace both `colors.xml` files with the palette above and delete the two `-v31` files. In `themes.xml` keep `Theme.MyApplication` and `Theme.TranslucentDialog`, add the new styles. `card.xml` radius 20dp; `chip.xml` radius 20dp, checked = `selected` fill, unchecked = `surface` fill with no stroke; `chip_text.xml` unchanged names.
- [ ] **Step 2:** Draw the five new vector icons (gear, info circle, back arrow, chevron right, record dot with ring) and the two new shape drawables.
- [ ] **Step 3: Verify the build.** Run `gradle :app:assembleDebug`. Expected: BUILD SUCCESSFUL, no missing resource errors.
- [ ] **Step 4: Manual check.** Install and open the app in light and dark: still works, colors are the fixed palette (no wallpaper tinting on Android 12+).
- [ ] **Step 5: Commit** `feat: fixed light/dark palette and shared styles for the new look`.

### Task 2: Settings page

**Files:**
- Create: `app/src/main/java/com/example/SettingsActivity.kt`, `app/src/main/java/com/example/Codecs.kt`, `res/layout/settings_page.xml`, `res/layout/row_switch.xml` (only if the switch row needs its own file)
- Modify: `AndroidManifest.xml`, `RecordActivity.kt`

**Interfaces:**
- Consumes: Task 1 styles and icons; `RecordActivity` (`settings`, `chips`, `saveSettings`, `setEnabled`, `onStateChanged`).
- Produces: `class SettingsActivity : RecordActivity()` (launched with `startActivity(Intent(context, SettingsActivity::class.java))`); `internal class Codec(val name: String, val decode: String, val encode: String, val description: String)` and `internal val CODECS: Array<Codec>` in `Codecs.kt` with the same 8 entries as today; `protected fun reloadSettings()` in `RecordActivity` (sets `settings = Core.loadSettings(this)`).

`settings_page.xml`: back arrow + `PageTitle` "Settings", locked banner `@+id/locked`, root `@+id/settings` holding two groups. Group label "VIDEO" then one card with rows Resolution, Frame rate, Video encoding; group label "AUDIO" then one card with rows Audio source and Merge Audio and Video. Reuse the same view IDs as the old `settings.xml` (`res_1080`, `res_720`, `res_480`, `res_custom`, `custom_resolution`, `width`, `height`, `fps_60`, `fps_30`, `fps_24`, `fps_custom`, `custom_fps`, `fps`, `audio_none`, `audio_mic`, `audio_internal`, `audio_both`, `merge`, `audio_header`) and add `@+id/codec_row` (tap target) and `@+id/codec_value` (TextView). Chips sit under their row title.

- [ ] **Step 1:** Move `Codec`/`CODECS` from `MainActivity` into `Codecs.kt` (keep the private copy in `MainActivity` until Task 4 so it still builds). Add `reloadSettings()` to `RecordActivity`.
- [ ] **Step 2:** Write `settings_page.xml` and declare `SettingsActivity` in the manifest (`exported=false`, theme `Theme.MyApplication`, `windowSoftInputMode=adjustPan`).
- [ ] **Step 3:** In `SettingsActivity` move these from `MainActivity` without behavior change: `setUpResolution`, `setUpFps`, `bind`, `setUpAudio`. Replace `setUpCodec` (Spinner) by: `codec_value` shows `settings.codec`; tapping `codec_row` opens an `AlertDialog` with a list adapter showing name, `"Decode: X · Encode: Y"` and description per item, entries with `encode == "—"` disabled and dimmed; choosing one sets `settings.codec`, calls `saveSettings()` and updates `codec_value`. `onStateChanged` does what `MainActivity` does for `settings`/`locked`: `setEnabled(panel, idle)`, alpha 0.6 when locked, banner text "Settings locked while recording is in progress.".
- [ ] **Step 4: Verify the build.** `gradle :app:assembleDebug` → BUILD SUCCESSFUL (Settings is not reachable from the UI until Task 4, so its behavior is verified in Step 5.)
- [ ] **Step 5: Manual check (after Task 4 links it).** Changing resolution/FPS/codec/audio/merge persists across app restarts; Custom shows fields; empty or non-numeric custom fields fall back to `1080`/`1920`/`30` with no crash; during a recording every control is disabled and the banner shows; at font scale 200% chip rows do not clip.
- [ ] **Step 6: Commit** `feat: separate Settings page with grouped rows`.

### Task 3: About page

**Files:**
- Create: `app/src/main/java/com/example/AboutActivity.kt`, `res/layout/about.xml`
- Modify: `AndroidManifest.xml`, `values/strings.xml` (optional, for long texts)

**Interfaces:**
- Consumes: Task 1 styles, `header_gradient`, `ic_back`, `mipmap/ic_launcher`.
- Produces: `class AboutActivity : Activity()` (plain, no recording state).

- [ ] **Step 1:** `about.xml`: `header_gradient` background, back arrow, centered 96dp app icon with rounded corners, app name in accent 28sp, version line `@+id/version`. Group "ABOUT": rows for a one-line app description, "Minimum Android version" → "10", "Core" → "Rust". Group "HELP": text rows "How to start recording" and "Add the Quick Settings tile" with a short explanation each. No links, no network.
- [ ] **Step 2:** `AboutActivity.onCreate` sets the layout, wires the back arrow to `finish()` and sets `version` from `packageManager.getPackageInfo(packageName, 0).versionName` ("Version 1.0"). Declare in the manifest (`exported=false`).
- [ ] **Step 3: Verify the build.** `gradle :app:assembleDebug` → BUILD SUCCESSFUL.
- [ ] **Step 4: Commit** `feat: About page`.

### Task 4: Home

**Files:**
- Modify: `res/layout/main.xml`, `layout-sw600dp/main.xml`, `layout/header.xml`, `layout/controller.xml`, `layout/recording.xml`, `layout/logs_header.xml`, `MainActivity.kt`
- Delete: `res/layout/settings.xml`, `res/layout/codec.xml` (only if no longer used)
- Modify: `RecordActivity.kt` only if needed

**Interfaces:**
- Consumes: Tasks 1–3 (`SettingsActivity`, `AboutActivity`, `CODECS` in `Codecs.kt`, `reloadSettings()`).
- Produces IDs in Home layouts: existing `list`, `start`, `stop`, `pause`, `clear`, `empty`, `badge`, `badge_text`, `dot`, `ready_icon`, `progress`, `status`, `detail`, `controls`, and in the recording row `name`, `info`, `play`, `share`, `delete`; new `open_settings`, `open_about` (top bar icon buttons, `contentDescription` "Settings" / "About"), `summary` (idle summary line), `info_tech` (second subtitle line, resolution · FPS · encoder).

- [ ] **Step 1:** Rewrite the layouts. Phone: top bar (title "Screen Recorder" `PageTitle`, `open_settings`, `open_about`) above the `ListView`; the list header is the record card (`controller.xml`) and the "RECORDINGS" group label row with "Clear all" (`clear`); rows are rounded cards (`recording.xml`); `start` is a round `fab` at bottom right in a `FrameLayout` over the list, 56dp, with the record icon, `contentDescription` "Start Recording". Tablet `sw600dp`: left column record card, right column recordings list, no inline settings. Empty state inside a card.
- [ ] **Step 2:** `controller.xml`: idle shows `ready_icon`, status "Ready to Record", `summary`; recording shows `badge`, big timer, `detail`, and round `pause`/`stop` buttons; processing shows `progress`. Keep all existing IDs so `onStateChanged` logic holds.
- [ ] **Step 3:** In `MainActivity` delete the settings code moved in Task 2 (`setUpResolution`, `setUpFps`, `bind`, `setUpCodec`, `setUpAudio`, `Codec`, `CODECS`, and the `settings`/`locked` handling in `onStateChanged`). Add `open_settings`/`open_about` click listeners. Override `onStart` to call `reloadSettings()` before `super.onStart()`, and make `refresh()`/`onStateChanged()` set `summary` from `settings.width`, `fps`, `codec` and `audio`, e.g. `"1080p · 30 FPS · H.264 / AVC · Mic"` (`"${settings.width}p"`; a custom width is shown the same way). Tapping `summary` opens Settings. Hide `start` unless state is `IDLE`. Row `info` keeps the date · size line; `info_tech` gets resolution · FPS · encoder; `name` is single-line with `ellipsize=end`.
- [ ] **Step 4: Verify the build.** `gradle :app:assembleDebug` → BUILD SUCCESSFUL, then `gradle :app:lintDebug` → no new errors.
- [ ] **Step 5: Manual check.** Phone light/dark, portrait and landscape, tablet size: start, pause, resume, stop; the timer survives rotation and a theme switch mid-recording; change audio to Mic on Settings, go back, tap the record button: the microphone permission prompt appears (Review Focus 1); while recording, open Settings and About: locked banner shows; play, share, delete, Clear all work; a recording with a very long name ellipsizes; font scale 200% and a 360dp-wide screen do not clip.
- [ ] **Step 6: Commit** `feat: new Home with record card, round start button and rounded history`.

### Task 5: Quick Settings dialog

**Files:**
- Modify: `res/layout/quick_dialog.xml`, `ui/QuickSettingsDialogActivity.kt`, `values/themes.xml` (dialog style)

**Interfaces:**
- Consumes: Task 1 styles. The view IDs `res_1080`, `res_720`, `res_480`, `fps_30`, `fps_60`, `audio_none`, `audio_mic`, `audio_internal`, `audio_both`, `merge`, `settings`, `locked` stay.

- [ ] **Step 1:** Restyle `quick_dialog.xml` with group label rows and pill chips; set a dialog theme with a 24dp-radius `card` window background and bottom gravity. Keep `AlertDialog`, `findChip` and the listener-after-`show()` trick.
- [ ] **Step 2:** Style the positive button accent, and red with text "Stop Recording" while recording.
- [ ] **Step 3: Verify the build.** `gradle :app:assembleDebug` → BUILD SUCCESSFUL.
- [ ] **Step 4: Manual check.** Open from the Quick Settings tile: chips select, Start Recording starts, the dialog closes; reopening while recording shows locked state and "Stop Recording" that stops and closes; looks right in light and dark.
- [ ] **Step 5: Commit** `feat: restyle the Quick Settings dialog`.

### Task 6: Docs and final check

**Files:**
- Modify: `README.md`

- [ ] **Step 1:** Update the structure list in `README.md`: add `SettingsActivity.kt`, `AboutActivity.kt`, `Codecs.kt`; mention the fixed palette.
- [ ] **Step 2:** Run `cd rust && cargo test` → all tests pass (no Rust change), and `gradle :app:assembleRelease` if signing is configured, otherwise `gradle :app:assembleDebug`.
- [ ] **Step 3:** Run the full manual list from Task 4 once more on the final build, including the tile.
- [ ] **Step 4: Commit** `docs: update structure for the new screens`.
