# MemeCam

A desktop app written in Rust. It takes video from your webcam, recognises **emotions** and
**hand gestures** locally, overlays a matching **meme** on the frame and exposes the result as a
**virtual camera called MemeCam** for Google Meet, Zoom, Teams and other apps. Everything runs
offline; frames never leave your computer.

| Platform | Role | Virtual camera |
|---|---|---|
| Windows 10/11 x64 | main target | yes (DirectShow, based on softcam) |
| macOS 14+ Apple Silicon / Intel | development and testing | no, preview window only |

The UI is available in English and Ukrainian (switch in the title bar; defaults to the system language).

## Installation (Windows)

1. Download `MemeCam-Setup-x64.exe` from GitHub Releases (or a CI artifact) and run it.
   The installer asks for administrator rights to register the camera. Nothing else needs to be
   installed (no OBS, Python or VC++ Redistributable).
2. **SmartScreen**: the installer is not code-signed, so Windows shows "Windows protected your PC".
   Click **More info → Run anyway**.
3. Start MemeCam from the Start menu.
4. **Restart your browser**, then in Google Meet open ⚙ Settings → Video → Camera → **MemeCam**.
   The same applies to Zoom and Teams.

Portable version: `MemeCam-portable-x64.zip`. Unzip it, run `install_camera.bat` (asks for
administrator rights) and then `MemeCam.exe`. Data is stored in `data\` next to the app.
Run `uninstall_camera.bat` to remove the camera.

Uninstalling via "Apps & features" also removes the MemeCam camera. Settings and memes stay in
`%APPDATA%\MemeCam` (delete the folder manually if you want them gone).

### Known limitations

- **Mirroring in Meet.** Meet shows *your own* self-view mirrored, so meme captions look reversed
  to you while everyone else sees them correctly. There is a "Mirror output" option in the settings.
- **Audio from video memes is ignored**: the virtual camera carries video only.
- **Windows N/KN** editions without the Media Feature Pack lack Media Foundation: video memes and
  the MSMF webcam backend won't work, and the app shows a link to the pack. Images and GIFs work.
- WebM/AVI/MKV depend on the codecs installed in the system. If a file doesn't open, convert it to MP4 (H.264).
- macOS has no virtual camera (that would require a CoreMediaIO extension signed with an Apple
  Developer ID), only the preview. Workaround: capture the MemeCam window in
  [OBS](https://obsproject.com) (Window Capture, crop to the preview), click **Start Virtual
  Camera** and pick **OBS Virtual Camera** in Meet/Zoom.

## Installation (macOS)

1. Download `MemeCam-macos-arm64.dmg` (Apple Silicon) or `MemeCam-macos-x64.dmg` (Intel) from
   GitHub Releases, open it and drag MemeCam into Applications.
2. The app is not signed with an Apple Developer ID, so the first launch is blocked ("Apple could
   not verify…"). Click **Done**, open System Settings → Privacy & Security, scroll down and click
   **Open Anyway** next to MemeCam. Or run once in Terminal:
   `xattr -dr com.apple.quarantine /Applications/MemeCam.app`
3. Allow camera access when asked.

## Usage

- **Auto / Manual** (`A` / `M`), in the bar under the preview. In Auto mode the meme follows the
  detected emotion or gesture (gestures take priority). In Manual mode the emotion you pick goes on air.
- **Memes tab**: one card per emotion and gesture. Click the name to put that emotion on air; click
  a thumbnail to make it the primary meme for that emotion; "+" adds a meme for it. Right-click a
  thumbnail for "Make primary", "Test on camera" and "Edit…".
- Keys: `1`–`8` emotions/gestures (as shown on the cards), `0` no meme, `A` auto, `M` manual,
  `⌘M` / `Ctrl+M` mini menu, `Esc` closes a dialog.
- **Mini menu** ("Collapse to mini menu" in the title bar, `⌘M`, or the tray icon): a small window
  that stays on top of all other apps, including Meet. It shows what is detected and what is on air;
  ▾ expands a quick-pick grid, ⤢ brings back the main window. Drag it by ⋮⋮; its position is remembered.
- **Camera & detectors tab**: camera selection, detectors, "Emotion on video", "Detection frames",
  sensitivity; below that, meme appearance, advanced settings and the library (export/import,
  advanced editor).
- A meme's own hotkey with Ctrl/Alt/Shift also works while the browser is focused.

### Your own memes

"Upload your meme" (or "+" on an emotion card) → drop or choose a file, add an optional caption and
pick the emotion or gesture. You can also drop files anywhere on the window.
Supported formats: PNG, JPG, WebP, BMP, GIF, animated WebP, APNG, MP4/MOV/M4V (H.264) and
WebM/AVI/MKV (if a system codec is available). The original is copied into the library and a
compressed clip cache is built once for playback, so no video is decoded during a call.

The advanced editor (right-click a thumbnail → "Edit…") offers:
- **Triggers**: emotion with a minimum confidence, gesture, combo (emotion + gesture), "person left
  the frame". Each trigger has a live "active now ✔" indicator. A meme without triggers is manual-only.
- **Playback**: while active / once / N seconds / loop; priority, weight, cooldown.
- **Hotkey**: press a key combination; conflicts are checked.
- **Appearance**: own corner, size and margin, or the global ones.
- **Video / animation**: trimming (timeline), speed 0.5–2×, chroma key (click the picture to pick
  the background colour), then "Apply".
- "Test" shows the meme on the camera for 3 seconds.

To move the library to another computer: Advanced → "Export library…" (`.memecam` file), then
"Import library…" on the other computer (merge without duplicates, or replace).

## Building

Requires stable Rust (1.88+) and internet access for the first build (`ort` downloads ONNX Runtime).

### macOS (Apple Silicon, development)

```bash
./scripts/fetch_models.sh                # palm/hand models (SHA-256 verified)
cargo run --release                      # with a camera
cargo run --release -- --input test.mp4  # from a file: video, image or a folder of images
cargo test
./scripts/bundle_macos.sh                # dist/MemeCam.app
./scripts/make_dmg.sh                    # dist/MemeCam.dmg (drag-to-Applications image)
```

Camera permission: with `cargo run` from a terminal, macOS asks for permission **for the terminal
app** (System Settings → Privacy & Security → Camera). That is expected. `MemeCam.app` has its own
`NSCameraUsageDescription`.

### macOS (Intel)

`ort` ships no prebuilt ONNX Runtime for `x86_64-apple-darwin`, so build it from source once
(~1 h; needs Xcode command line tools, CMake and Python 3) and link it statically:

```bash
./scripts/build_ort_macos_x64.sh
export ORT_LIB_LOCATION="$PWD/third_party/onnxruntime/dist"
./scripts/fetch_models.sh
cargo run --release
```

### Windows x64

Requires Visual Studio 2022 Build Tools (C++ and Windows SDK), CMake (installed with VS) and
[Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer.

```powershell
.\scripts\fetch_models.ps1
cargo build --release          # also builds target\release\memecam_cam.dll (softcam)
cargo test --release
.\scripts\package_windows.ps1  # dist\MemeCam-Setup-x64.exe and dist\MemeCam-portable-x64.zip
```

For development without the installer, register the camera from `target\release` with
`regsvr32 memecam_cam.dll` (as administrator) or the "Install" button in the settings.

Cross-compiling from a Mac (`cargo xwin build --target x86_64-pc-windows-msvc`) is
**experimental and unsupported**; Windows builds are meant to be produced by CI. For a quick type
check from a Mac, `cargo check --target x86_64-pc-windows-msvc` with a stub C compiler is enough.

### CI

`.github/workflows/build.yml` runs fmt, clippy `-D warnings`, tests and a release build on
`macos-latest` (Apple Silicon), `macos-15-intel` (Intel) and `windows-latest`. The Intel job builds
ONNX Runtime from source on the first run and caches it. The Windows job builds the installer and the portable zip.
Pushing a `v*` tag creates a GitHub Release with the artifacts.

## Project layout

```
src/
  main.rs, app/        egui UI (sidebar, preview, mini menu, library, tray, global hotkeys)
  config.rs            config.toml
  pipeline/            capture and compositing threads, capture sources, compositor, sinks (preview, softcam)
  detect/              YuNet, FER+, MediaPipe palm/hand, gesture rules, smoothing, inference thread
  memes/               library, import, .clip cache, chroma key, decoders (image / AVFoundation / Media Foundation)
  selector.rs          meme selection (pure logic)
assets/                models, starter memes, placeholders, fonts
third_party/softcam    virtual camera (MIT), third-party code
```

Data lives in `%APPDATA%\MemeCam` / `~/Library/Application Support/MemeCam` (`config.toml`,
`memes/`, `logs/`). Every 10 seconds the log records the average time of each stage, FPS, CPU and RAM.
`memecam --bench-overlay` runs a quick compositing benchmark without a camera.

More documents: [DECISIONS.md](DECISIONS.md) (design decisions and deviations from the spec),
[TESTING.md](TESTING.md) (automated tests and the manual Windows checklist),
[assets/models/LICENSES.md](assets/models/LICENSES.md) (model and asset licences).
