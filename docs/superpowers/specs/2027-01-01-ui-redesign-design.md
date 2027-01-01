# UI/UX redesign: design

Status: approved by the user on 2027-01-01. The approach (split screens, About added) is chosen by the user. The items marked "my call" (palette, no Monet, floating button, English texts, dialog kept as `AlertDialog`) are mine and can still change.

## Intent

Make the app look and feel like the reference screenshots (a soft note-taking app): pale background, large rounded white cards, small grey group labels outside the cards, rows with icon + title + subtitle + chevron, one blue accent, large page titles with a back arrow, a round blue floating button for the main action. The goal is a calmer, more modern app, not only new colors.

The reference archive has 6 images. Five are the note app (the style source). One (`IMG_20261123_211359_930.jpg`, a web page "PULSA AI") is ignored; its style is unrelated.

## References

The five style images are copied to `2027-01-01-ui-redesign-refs/` next to this file (my call, so the builder can see them). Mapping:

- `..._184750_558.jpg`: list screen. Model for Home: rounded white rows on a pale background, round blue floating button bottom right.
- `..._184750_623.jpg`: about screen. Model for About: gradient background, centered icon and large accent title, version line, group label above a white card of rows with chevron.
- `..._184750_950.jpg`: settings screen. Model for Settings: back arrow, large title, group labels (small, grey) above white cards, rows with icon, title, optional subtitle or value, and chevron.
- `..._184750_931.jpg`: theme picker. Only the card shape and spacing matter; no theme picker is built.
- `..._184751_277.jpg`: editor. Only the pastel background and soft floating panels matter.

Where the text of this document and the images disagree, this document wins (for example, recording rows keep three icon buttons instead of the three-dot menu).

## Goals

- Three screens in the reference style: **Home**, **Settings** (separate page), **About** (new page).
- Quick Settings dialog restyled to match.
- Light and dark theme, following the system.
- Every current function stays: resolution presets + custom, FPS presets + custom, codec choice with support info, audio source, merge switch, start/pause/stop, recording time, history (play, share, delete, clear all), settings locked while recording, Quick Settings tile.
- Touch targets at least 48dp. Subtitle text keeps readable contrast.

## Non-goals

- No change in the Rust core, the service, the tile, the manifest permissions, the stored settings or history.
- No Compose, AppCompat or Material library. The project stays on plain Android Views (decision from the Rust-core design: light APK, low RAM).
- No new recording features. No wallpaper/theme picker like the reference has.
- No translation of the UI. Texts stay English as today (my call; the app is English now).

## Anti-goals

- A screen that looks like the reference but loses the locked-while-recording behavior or the custom resolution/FPS fields.
- A visible slowdown or extra RAM from blur or heavy effects. No real-time blur.

## Constraints

- `minSdk` 29. Plain `android.app.Activity`, `ListView`, framework widgets.
- `RecordActivity` is the base of screens that show state; `onStateChanged` must keep working on any screen that can start or lock.
- The Quick Settings dialog finds its chips by ID through `findChip`; the IDs and the `chips()` helper keep working.
- Component class names and the application ID stay (`MainActivity` stays the launcher).

## Approaches

1. **Restyle only**, same single screen. Smallest risk, does not feel like the reference.
2. **Restyle + split screens like the reference** (picked by the user, with About added). Home holds the record card and history; Settings is its own page made of grouped rows; About is its own page.
3. Compromise: Home keeps settings inline, Settings only as a sheet. Half-way; rejected by the user.

Toolkit: plain Views with drawables and styles (my call, follows the existing constraint). Compose or Material would add size and RAM.

## Design

### Visual language (my calls)

- **Colors.** Fixed palette, Monet dropped so the look is the same on every phone. Light: background `#F5F6F8`, card `#FFFFFF`, text `#111318`, secondary text `#6B7280`, accent blue `#4C7DFF`, divider `#E6E8EC`. Dark: background `#0F1115`, card `#1B1E24`, text `#ECEEF2`, secondary `#9AA1AD`, accent `#7FA2FF`. Record/stop red `#E5484D` (dark `#FF8A8E`). The exact values can be tuned by the builder.
- **Shapes.** Cards radius 20dp, no stroke, no shadow (or a very soft one). Pill chips radius 20dp. Buttons and floating button fully round.
- **Type.** Page title 28sp medium; row title 16sp; row subtitle 13sp secondary; group label 13sp secondary, 16dp start padding, above its card.
- **Motion.** Press feedback on rows and buttons (ripple + slight scale, 100ms). Screen change uses a short fade/slide. No blur.
- **Header.** On Home and About, a soft vertical/diagonal gradient from accent tint to background (about 15% opacity of accent) for the top area, like the About reference.

### Home (`MainActivity`)

- Top bar: page title "Screen Recorder" on the left; icon buttons for Settings (gear) and About (info) on the right.
- **Record card** (white, radius 20dp) at the top of the list:
  - Idle: icon, "Ready to Record", one-line summary of current setup ("1080p · 30 FPS · H.264 · Mic"), tapping the summary opens Settings.
  - Recording / paused: red dot + "REC"/"PAUSED" pill, big timer, "1080x2400 @ 30 FPS · H.264 / AVC", Pause/Resume and Stop round buttons.
  - Processing: progress indicator + "Saving & Finalizing…" and the same hint text as today.
- **Floating round blue button** (bottom right) with a record icon starts a recording; while recording or processing it is hidden (controls live in the record card). Rejected alternative: keep a full-width Start button in the card; the FAB matches the reference.
- **Recordings group**: label "RECORDINGS" with a "Clear all" text button on the same line. Each recording is a white rounded row: name, subtitle (date · size), a second subtitle line with resolution · FPS · encoder, and a three-dot-style action area. To keep one tap per action and the current behavior, rows keep play, share and delete as three icon buttons (48dp). Empty state: icon + "No Recordings Yet" + hint, inside a card.
- Tablet (`sw600dp`): left column = record card, right column = recordings list. Settings and About still open as pages (no inline settings).
- The whole list scrolls as one `ListView` with the record card as header (as today on phones).

### Settings (new `SettingsActivity`, extends `RecordActivity`)

- Page: back arrow, large title "Settings".
- Banner "Settings locked while recording is in progress." at top when not idle; all controls disabled and dimmed, as today.
- Groups, each one white card with rows, group label above:
  - **VIDEO**: Resolution (chips 1080p / 720p / 480p / Custom, Width/Height fields when Custom); Frame rate (chips 60 / 30 / 24 / Custom, field when Custom); Video encoding (row with the current codec as value; tapping opens a dialog list with the codec name, "Decode: · Encode:" line and description, unsupported entries disabled as today).
  - **AUDIO**: Audio source (chips Mute / Microphone / Device Audio / Mic & Device); Merge Audio and Video (switch row with subtitle).
- Each row: icon (tinted accent) + title + subtitle; chips sit under the title of their row.
- Uses the same setting logic as today (`bind`, `chips`, preset detection, `saveSettings`). The code moves from `MainActivity` into `SettingsActivity`; no behavior change.
- Chips are pill-shaped: selected = accent tint background + accent text, unselected = neutral background.

### About (new `AboutActivity`, plain `Activity`)

- Back arrow, gradient background.
- Centered app icon (launcher icon, rounded), app name large in accent, version line from `versionName` (`PackageManager`).
- Group **ABOUT**: rows with short description of the app (custom resolution and FPS, codecs, mic + device audio, Quick Settings tile), "Minimum Android version: 10", "Core: Rust".
- Group **HELP**: "How to start recording" (short text row), "Add the Quick Settings tile" (short text row).
- No network, no external links (nothing in the app points to any; I did not invent a website or author).

### Quick Settings dialog (`QuickSettingsDialogActivity`)

- Same behavior and IDs. Restyled as a rounded 24dp bottom-aligned sheet look using the card color, pill chips, accent "Start Recording" button and red "Stop Recording" when recording. Still an `AlertDialog`-based window with translucent theme (my call: cheapest path that keeps `findChip` working).

### Navigation

- Home → Settings and Home → About via top bar icons. Back arrow and system back return to Home. `MainActivity` keeps `singleTop`. `SettingsActivity` and `AboutActivity` are declared in the manifest, not exported.
- A recording can start/stop from Home only (and from the tile/dialog). Opening Settings during a recording shows it locked.

## What is left to the builder

- Exact color values, spacing, and icon drawables (new vector icons: gear, info, chevron, back arrow, cloud-free icons only).
- Animation details, as long as they stay light.
- Splitting `MainActivity` logic into `SettingsActivity` without changing behavior.
- Updating `README.md` structure section and the `Theme.*` styles.

## How it will be checked

- Build with Android Studio/Gradle (`gradle :app:assembleDebug`), run on an emulator or device in light, dark, portrait, landscape and a tablet size.
- `cd rust && cargo test` still passes (no Rust change expected).
- Manual checks: start/pause/stop, locked settings during recording, custom resolution/FPS persist, codec choice persists, history actions, Quick Settings dialog, tile.
- Note: this machine has no Android SDK, Gradle or Rust toolchain installed, so the build and screenshots cannot be verified here unless they are installed.
