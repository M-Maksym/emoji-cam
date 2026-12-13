# Testing

## Automated tests

```bash
./scripts/fetch_models.sh   # otherwise tests that need the models are skipped with a SKIP message
cargo test --release
```

- Unit tests: gestures (synthetic landmarks, "heart"), smoothing/hysteresis, selector (triggers,
  priority, weight, cooldown, playback modes, no repeats, primary meme), library model (serde,
  migration), `.clip` (write/read, timing, speed), chroma key, compositor (alpha, corners, frame
  edges), config (defaults, corrupt file), import, `.memecam` export/import, hotkey parser,
  categories, OKLCH colours, UI language switching.
- `tests/pipeline.rs`: real models on the photos in `tests/data/faces`. Checks that the face is
  found, the emotion is "joy", the 👍 gesture is recognised, and that the full pipeline
  (FileSource → threads → selector → compositor) puts the meme in the frame corner.
- `tests/video.rs`: MP4 decoding with the system decoder, import with trim and chroma key,
  FileSource playing a video. Skipped on Windows when Media Foundation is missing.

## Manual checklist (Windows 10/11 x64)

Ideally on a "weak" laptop (i3/i5, 8 GB RAM, no discrete GPU).

### Installation
- [ ] `MemeCam-Setup-x64.exe` → SmartScreen "More info → Run anyway" → UAC → installs without errors.
- [ ] No prompts to install the VC++ Redistributable, .NET, Python, etc.
- [ ] After installation, the hint to restart the browser is shown.
- [ ] `C:\Program Files\MemeCam` contains `MemeCam.exe`, `memecam_cam.dll`, `DirectML.dll`, `vcruntime140*.dll`, `msvcp140.dll`, `assets\`.
- [ ] The Start menu shortcut launches the app; "Camera & detectors" says the virtual camera is installed.

### Camera in Meet
- [ ] Chrome → meet.google.com → settings → video: **MemeCam** is in the list.
- [ ] With MemeCam selected, the camera video is visible, no black screen. While the app starts, the "MemeCam запускається… / Starting…" placeholder is shown.
- [ ] Same in Edge, Zoom and Teams (desktop).
- [ ] Smile → the "joy" meme appears within ~1 s and does not flicker.
- [ ] 👍 / ✌ / ✋ / ✊ / 👌 / ❤ → the matching memes; a gesture overrides an emotion.
- [ ] Leaving the frame → "Зараз повернусь" (BRB) after ~1 s.
- [ ] Picking a meme manually in the sidebar shows up in Meet immediately; "No meme" removes it; "Auto" restores automatic mode.
- [ ] Switching Auto → Manual (button and `M` key) does not freeze the app.
- [ ] A meme's Ctrl/Alt hotkey works while the browser is focused.
- [ ] "Mirror output" flips the frame.
- [ ] A second tab / two apps using MemeCam at once both work.

### Mini menu
- [ ] "Collapse to mini menu" / `Ctrl+M` hides the main window and shows the mini menu.
- [ ] The mini menu stays on top of the browser with Meet, including after clicking into Meet.
- [ ] It can be dragged by ⋮⋮; the position is restored after restarting the app.
- [ ] ▾ expands/collapses the quick-pick grid; picking a tile puts that meme on air at once.
- [ ] Keys `1`–`8`, `0`, `A`, `M` work while the mini menu is focused.
- [ ] ⤢ and the tray item "Show MemeCam" bring back the main window.

### Memes
- [ ] Add PNG, JPG, GIF and MP4 (via the button and drag & drop); all appear with thumbnails.
- [ ] MP4 on a green background: chroma key with the colour picker → "Apply" → the background is transparent on the camera.
- [ ] Video trim and speed affect playback; playback is smooth.
- [ ] Trigger, priority, cooldown, "Once" and "N seconds" really change the behaviour.
- [ ] Export `.memecam` on a Mac → import on Windows: all memes and settings are there.
- [ ] A broken file in the library is marked ⚠; everything else works.

### Detectors and performance
- [ ] Detection on, 720p30, 8 Hz: process CPU ≤ 20% (Task Manager), RAM ≤ 250 MB.
- [ ] Both detectors off: CPU ≤ 5%, RAM ≤ 120 MB, manual selection works.
- [ ] Camera → output latency ≤ 100 ms (`latency_cam_to_out` in the log at `%APPDATA%\MemeCam\logs`).
- [ ] Minimised window: the camera in Meet keeps working.

### Errors
- [ ] Camera used by another app → a clear message and a "Retry" button.
- [ ] Unplug the USB camera during a call → Meet shows the last frame with a "camera disconnected" banner; it recovers on its own after reconnecting.
- [ ] Second MemeCam launch → does not start; the first window comes to the front.
- [ ] Windows N without the Media Feature Pack: images/GIFs work; for video, a link to the pack is shown.

### Uninstallation
- [ ] "Apps & features" → MemeCam → Uninstall: the MemeCam camera is gone from Meet (after restarting the browser).

## Measurements on macOS (M1 Pro, development, `--input` with photos)

| Mode | Output | Detection | Process CPU | RSS |
|---|---|---|---|---|
| Detectors on | 30 fps | 8 Hz | ~4–5% | ~210–225 MB |
| Detectors off | 30 fps | — | ~1% | ~150 MB |

Compositing: ~0.3 ms/frame. Detection averages ~24 ms per tick (face 3.5, emotion 14 at ≤5 Hz,
hands 10). Camera → output latency ~20 ms. On macOS the RSS includes the window's GL context
memory, so the budget from spec §9 has to be confirmed on the target Windows laptop using the
checklist above.
