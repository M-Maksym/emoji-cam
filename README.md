# MemeCam

**MemeCam reacts to your face and hands with memes, live, in your video calls.**

Smile and a happy cat pops up in the corner of your video; give a thumbs up and everyone on the call
sees a thumbs-up meme. MemeCam watches your webcam, recognises emotions and hand gestures, and adds
a matching meme to the picture. On Windows the result shows up as a separate camera called
**MemeCam**, which you pick in Google Meet, Zoom, Teams or any other video app.

Everything runs **offline on your computer**. No account, no cloud, and video frames never leave
your machine.

<p align="center">
  <!-- SCREENSHOT: main window, camera preview with a meme on air and the Memes tab open -->
  <img src="docs/screenshots/main-window.png" alt="MemeCam main window" width="800">
</p>

**[⬇ Download the latest release](https://github.com/M-Maksym/emoji-cam/releases/latest)**

---

## Features

- **Emotion detection**: joy, sadness, anger, surprise and neutral, recognised from your face in
  real time.
- **Hand gestures**: thumbs up, thumbs down, open palm (wave), peace ✌, fist, OK 👌, heart ❤
  (two hands, or a one-hand "finger heart"), **pray** 🙏 (palms together under your nose) and
  **scuba cat** 🐱 (one hand on your nose while the other waves).
- **Virtual camera (Windows)**: MemeCam appears as a webcam in Meet, Zoom, Teams, OBS, Discord and
  browsers. There is nothing extra to install: no OBS, no Python, no drivers.
- **Starter meme pack** with a meme for every emotion and gesture, so it works out of the box.
- **Your own memes**: PNG, JPG, WebP, GIF, animated WebP, APNG and video (MP4, MOV, WebM…). Drop a
  file on the window and pick the emotion or gesture it belongs to.
- **Auto and Manual modes**: let MemeCam follow your face, or put a meme on air yourself with one
  keypress (`1`–`8`, `0` for none).
- **Mini menu**: a small always-on-top panel that stays visible over your call, showing what is
  detected and what is on air, with a quick-pick grid.
- **Advanced meme editor**: triggers (emotion with a confidence threshold, gesture, emotion +
  gesture combo, "left the frame"), playback mode, priority, cooldown, per-meme hotkeys, position
  and size, video trimming, speed and **chroma key** (green-screen removal).
- **Library export/import**: move all your memes to another computer as a single `.memecam` file.
- **English and Ukrainian UI**, chosen from your system language and switchable in the title bar.

<p align="center">
  <!-- SCREENSHOT: a gesture being recognised (e.g. thumbs up) with the meme shown on the video -->
  <img src="docs/screenshots/gesture.png" alt="Gesture recognised and meme on air" width="390">
  <!-- SCREENSHOT: the mini menu floating over a Google Meet call -->
  <img src="docs/screenshots/mini-menu.png" alt="Mini menu over a video call" width="390">
</p>

## Download

Get the files from the **[Releases page](https://github.com/M-Maksym/emoji-cam/releases/latest)**
(under **Assets** at the bottom of the release):

| Your computer | File |
|---|---|
| Windows 10/11 (64-bit), installer, **recommended** | `MemeCam-Setup-x64.exe` |
| Windows 10/11 (64-bit), portable, no installation | `MemeCam-portable-x64.zip` |
| Mac with Apple Silicon (M1/M2/M3/M4) | `MemeCam-macos-arm64.dmg` |
| Mac with an Intel processor | `MemeCam-macos-x64.dmg` |

Not sure which Mac you have? Open the Apple menu → **About This Mac**: "Chip: Apple M…" means Apple
Silicon, "Processor: Intel…" means Intel.

| Platform | Virtual camera for calls | Preview window |
|---|---|---|
| Windows 10/11 x64 | ✅ yes | ✅ |
| macOS 14+ (Apple Silicon / Intel) | ❌ no ([workaround](#using-memecam-in-calls-on-macos)) | ✅ |

## Installation

### Windows

1. Download and run `MemeCam-Setup-x64.exe`. It asks for administrator rights to register the
   MemeCam camera.
2. The installer is not code-signed, so Windows SmartScreen may say "Windows protected your PC".
   Click **More info → Run anyway**.
3. Start MemeCam from the Start menu.
4. **Restart your browser** (or Zoom/Teams), then choose **MemeCam** as the camera. In Google Meet:
   ⚙ Settings → Video → Camera → **MemeCam**.

**Portable version:** unzip `MemeCam-portable-x64.zip`, run `install_camera.bat` once (asks for
administrator rights), then `MemeCam.exe`. Settings and memes are stored in `data\` next to the app.
Run `uninstall_camera.bat` to remove the camera.

**Uninstalling:** use "Apps & features". This also removes the MemeCam camera. Your settings and
memes stay in `%APPDATA%\MemeCam`; delete that folder if you want them gone.

### macOS

1. Download the `.dmg` for your Mac, open it and drag **MemeCam** into **Applications**.
2. MemeCam is not signed with an Apple Developer ID, so macOS blocks the first launch ("Apple could
   not verify…"). Click **Done**, then open **System Settings → Privacy & Security**, scroll down
   and click **Open Anyway** next to MemeCam.
   Alternatively, run this once in Terminal:
   ```bash
   xattr -dr com.apple.quarantine /Applications/MemeCam.app
   ```
3. Allow camera access when asked.

<p align="center">
  <!-- SCREENSHOT: macOS System Settings → Privacy & Security with the "Open Anyway" button -->
  <img src="docs/screenshots/macos-open-anyway.png" alt="Open Anyway in macOS Privacy & Security" width="600">
</p>

#### Using MemeCam in calls on macOS

macOS only lets apps signed with an Apple Developer ID add a virtual camera, so on a Mac MemeCam
shows the result in its own window. To send it to a call:

1. Install [OBS Studio](https://obsproject.com) (free).
2. In OBS add a source: **Window Capture → MemeCam**, then crop it to the video preview.
3. Click **Start Virtual Camera**.
4. In Meet/Zoom choose **OBS Virtual Camera** as your camera.

## How to use

1. Start MemeCam. It opens your webcam and shows the preview with a starter meme for each emotion
   and gesture.
2. Make a face or a gesture, and the matching meme appears in the corner of the video.
3. Pick **MemeCam** (Windows) or **OBS Virtual Camera** (macOS) as the camera in your call.

<p align="center">
  <!-- SCREENSHOT: Memes tab with emotion and gesture cards -->
  <img src="docs/screenshots/memes-tab.png" alt="Memes tab" width="390">
  <!-- SCREENSHOT: Camera & detectors tab -->
  <img src="docs/screenshots/settings-tab.png" alt="Camera and detectors settings" width="390">
</p>

### Modes and keys

| Key | Action |
|---|---|
| `A` | **Auto**: the meme follows your detected emotion or gesture (gestures win) |
| `M` | **Manual**: you choose what is on air |
| `1`–`8` | Put an emotion/gesture on air (numbers are shown on the cards) |
| `0` | No meme |
| `⌘M` / `Ctrl+M` | Collapse to the mini menu |
| `Esc` | Close a dialog |

Per-meme hotkeys with Ctrl/Alt/Shift also work while your browser is in focus.

### Gestures

| Gesture | How to show it |
|---|---|
| 👍 Thumbs up / 👎 Thumbs down | Fist with the thumb pointing up / down |
| ✋ Open palm | Open hand, all fingers spread |
| ✌ Peace | Index and middle fingers up |
| ✊ Fist | Closed fist, thumb tucked |
| 👌 OK | Thumb and index fingertips touching, other fingers up |
| ❤ Heart | Two hands forming a heart, or a one-hand "finger heart" (thumb and index crossed) |
| 🙏 Pray | Palms pressed together, fingers up, under your nose |
| 🐱 Scuba cat | Touch your nose with one hand and wave with the other |

Hold a gesture for about half a second. Turn on **Detection frames** in *Camera & detectors* to see
what MemeCam recognises.

### Adding your own memes

Click **Upload your meme** (or **+** on an emotion/gesture card), drop or choose a file, add an
optional caption and pick the emotion or gesture. You can also drop files anywhere on the window.

- Formats: PNG, JPG, WebP, BMP, GIF, animated WebP, APNG, MP4/MOV/M4V (H.264), and WebM/AVI/MKV
  if your system has the codec. If a video doesn't open, convert it to MP4 (H.264).
- Click a thumbnail to make it the **primary** meme for that card. Right-click it for
  **Test on camera** and **Edit…** (triggers, playback, hotkey, position, trimming, speed,
  chroma key).
- To move your library to another computer: *Camera & detectors → Library → Export library…*,
  then **Import library…** on the other machine.

### Mini menu

Click **Collapse to mini menu** (or press `⌘M` / `Ctrl+M`, or use the tray icon) to get a small
window that stays on top of everything, including your call. It shows what is detected and what is
on air; ▾ opens a quick-pick grid and ⤢ brings back the main window.

## Privacy

All recognition happens locally with small on-device models. MemeCam has no network features and
does not send or store your video anywhere. Settings, memes and logs live in
`%APPDATA%\MemeCam` (Windows) or `~/Library/Application Support/MemeCam` (macOS).

## Known limitations

- **Mirrored captions in Meet.** Meet mirrors *your own* self-view, so meme text looks reversed to
  you while everyone else sees it correctly. See *Mirror output* in the settings.
- **No audio** from video memes: the virtual camera carries video only.
- **Windows N/KN** editions need the Media Feature Pack for video memes; images and GIFs work
  without it (the app shows a link).
- **No virtual camera on macOS** (see the [OBS workaround](#using-memecam-in-calls-on-macos)).
- Detection needs reasonable light and your face and hands fully in the frame.

---

## For developers

MemeCam is written in Rust (egui UI, ONNX Runtime for inference: YuNet face detection, FER+
emotions, MediaPipe palm and hand landmarks). Requires stable Rust 1.88+; the first build needs
internet access (`ort` downloads ONNX Runtime).

### macOS (Apple Silicon)

```bash
./scripts/fetch_models.sh                # palm/hand models (SHA-256 verified)
cargo run --release                      # with a camera
cargo run --release -- --input test.mp4  # from a file: video, image or a folder of images
cargo test
./scripts/bundle_macos.sh                # dist/MemeCam.app
./scripts/make_dmg.sh                    # dist/MemeCam.dmg
```

With `cargo run` from a terminal, macOS asks for camera permission **for the terminal app**; that is
expected. `MemeCam.app` has its own permission prompt.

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

Requires Visual Studio 2022 Build Tools (C++ and Windows SDK), CMake and
[Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer.

```powershell
.\scripts\fetch_models.ps1
cargo build --release          # also builds target\release\memecam_cam.dll (softcam)
cargo test --release
.\scripts\package_windows.ps1  # dist\MemeCam-Setup-x64.exe and dist\MemeCam-portable-x64.zip
```

Without the installer, register the camera from `target\release` with `regsvr32 memecam_cam.dll`
(as administrator) or the **Install** button in the settings. Cross-compiling from a Mac is
experimental and unsupported; Windows builds come from CI.

### Starter memes

`assets/default_memes/` holds the starter pack and `defaults.json`. The hand-picked GIF/WebP/MP4
memes are listed in `MEDIA` in `scripts/gen_assets.py`; the caption cards are generated by the same
script (`python3 scripts/gen_assets.py`, needs Pillow). The first entry for each emotion or gesture
in `defaults.json` becomes its primary meme.

### CI and releases

`.github/workflows/build.yml` runs fmt, clippy `-D warnings`, tests and a release build on
`macos-latest` (Apple Silicon), `macos-15-intel` (Intel) and `windows-latest`, and produces the
installer, the portable zip and the two DMGs. Pushing a `v*` tag publishes them as a GitHub Release.

### Project layout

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

Logs record per-stage timings, FPS, CPU and RAM every 10 seconds. `memecam --bench-overlay` runs a
compositing benchmark without a camera.

More: [DECISIONS.md](DECISIONS.md) (design decisions), [TESTING.md](TESTING.md) (tests and the
manual checklist), [assets/models/LICENSES.md](assets/models/LICENSES.md) (model and asset
licences).

## License

[MIT](LICENSE). Third-party models and components keep their own licences, see
[assets/models/LICENSES.md](assets/models/LICENSES.md).
