# Decisions made during implementation

A short log of decisions that the spec (`MemeCam_spec.md`) did not cover, or deviations from it, with reasons.

## Build and dependencies

1. **Windows: dynamic CRT instead of `+crt-static` (deviation from spec §10.2).**
   pyke's prebuilt static ONNX Runtime library (`ort` 2.0.0-rc.15, ORT 1.31) is compiled with `/MD`
   (`onnxruntime.lib` contains `/DEFAULTLIB:MSVCRT` and `msvcprt` directives). Mixing it with
   `+crt-static` does not link (LNK2038/LNK4098). So `MemeCam.exe` uses the dynamic CRT, and
   `vcruntime140.dll`, `vcruntime140_1.dll` and `msvcp140.dll` are shipped **next to the exe**
   (app-local deployment, permitted by Microsoft's licence). Users install nothing separately, so the
   requirement "no VC++ Redistributable as a separate dependency" still holds. `memecam_cam.dll`
   (softcam) is built with the static CRT (`/MT`).
   Future alternatives: build ORT with `--enable_msvc_static_runtime` on CI (~1 h, cacheable) and
   bring back `+crt-static`, or switch to `tract-onnx`.
2. **DirectML.dll ships with the app.** The only prebuilt ORT for `x86_64-pc-windows-msvc`
   includes the DirectML EP. Inference itself is forced onto the CPU (see item 6).
3. **Media Foundation is delay-loaded** (`/DELAYLOAD:mfplat.dll`, `mfreadwrite.dll`, `mf.dll` in
   `build.rs`). On Windows N/KN without the Media Feature Pack the exe still starts; the DLLs are
   checked before any MF call and a message with a link to the pack is shown.
4. **softcam is patched at build time; vendored files stay untouched.** `build.rs` copies
   `third_party/softcam/src` into `OUT_DIR` and replaces the filter name → `MemeCam`, the CLSID →
   `{4516B99E-4D7E-4F8E-817A-DE363C576C2A}`, and the shared memory / mutex names
   (`"DirectShow Softcam/…"` → `"MemeCam/…"`), so MemeCam never collides with other softcam-based
   apps. If upstream changes these strings, the build fails with an explicit message. The DLL is
   built with our own `third_party/softcam_build/CMakeLists.txt`.
5. **The camera DLL is loaded at runtime (`libloading`)** instead of being linked. Without it the app
   runs in preview-only mode. `scCreateCamera(w, h, 0.0)`: framerate 0 because the compositor paces
   frames. The frame format was checked in softcam's source: 24-bit BGR, top-down rows (softcam
   flips them for the DIB itself).
6. **ONNX Runtime: CPU only.** `AutoDevicePolicy::PreferCPU` plus an explicit CPU EP. By default
   ort registers CoreML on macOS (more memory, less predictable). The allocator arena is disabled;
   `intra=2, inter=1`, `GraphOptimizationLevel::Level3` as in the spec.
7. **macOS: `MACOSX_DEPLOYMENT_TARGET=14.0` and explicit linking of `libclang_rt.osx.a`** (in
   `build.rs`). The static ORT uses `@available` (`___isPlatformVersionAtLeast`), and rustc does not
   always pull in compiler-rt.

## Models

8. **YuNet with a dynamic input** (`face_detection_yunet_2023mar_dyn.onnx`, script
   `scripts/yunet_dynamic.py`). The original declares a fixed 640×640 input although the graph is
   size-agnostic (Reshape with `-1`, Resize by scale). Detecting at 320 px instead of 640×640 takes
   ~3.5 ms instead of ~13 ms.
9. **FER+ quantized to int8** (`emotion-ferplus-8-int8.onnx`, `scripts/quantize_ferplus.py`,
   MatMul/Gemm only). The fp32 model took ~90 MB of RSS and broke the 250 MB budget; the int8 one
   adds ~30 MB. Top-1 agreement with fp32 is 99.5% on synthetic inputs, and results on the test photos
   are identical. The derived models are committed (0.2 MB and 19 MB); `fetch_models --all`
   downloads the originals.
10. **The emotion classifier runs at most at 5 Hz** (the most expensive model, ~14 ms on an M1).
    Face detection, presence and gestures run at `rate_hz`. Smoothing covers ~1.25 s.
11. **`analysis_width` = 320** (as in the spec). Both YuNet and the palm detector use this frame;
    hand landmarks are computed on the full-resolution frame.
12. **Hands: up to two at a time.** Palm detection runs about once a second (every `rate_hz` runs)
    or when a hand is lost; in between, hands are tracked by ROIs from the landmarks (as in MediaPipe).
    A second hand is picked up at the next palm detection (≤1 s). Needed for the "heart" gesture.
13. **"Heart" gesture**: two hands, index fingertips together on top, thumb tips together below,
    wrists lower. Two-hand gestures take priority over one-hand gestures.

## Meme logic

14. **Every meme, including still images, is stored as a `.clip`** (one frame for stills). One
    playback path; chroma key works for images and GIFs as well, not only for videos.
15. **Speed is applied at playback time** and does not rebuild the cache. Trim and chroma key rebuild
    the cache in the background after "Apply".
16. **Long videos are trimmed automatically on import** to the first `max_clip_seconds`; the user
    can then move the trim sliders. GIF/WebP animations are capped at 60 s.
17. **Manual mode always loops the meme**, regardless of its `Playback`. "Test" shows a meme for 3 s
    on top of any mode.
18. **`Once` / `FixedDuration` memes are "spent" after finishing** while their trigger stays active.
    The meme is not restarted until the trigger goes away and fires again.
19. **Cooldown is checked before choosing by priority.** A meme on cooldown does not block
    lower-priority ones.
20. **The current meme is not re-rolled on every frame.** While it is among the best candidates it
    stays. Weighted random choice and "no repeat twice in a row" apply only when the meme changes.
21. **Keys `1`–`8`** select the corresponding emotion/gesture (see items 32–33); `0` = no meme,
    `A` = auto, `M` = manual. These keys without modifiers cannot be assigned to a meme as its hotkey.
22. **Global hotkeys** are registered only for combinations with a modifier (Ctrl/Alt/Shift/Cmd),
    so plain keys are never captured system-wide. They can be turned off under "Advanced".
23. **The advanced library editor** is a panel that replaces the preview (the spec allowed either option).

## Other

24. **Second instance**: `single-instance` (a named mutex on Windows). A second launch creates
    `activate.signal` in the data folder; the first instance shows and focuses its window within
    ≤0.7 s and deletes the file.
25. **Portable mode**: if `portable.txt` lies next to the exe, data is stored in `data\` beside it.
    `MEMECAM_DATA_DIR` / `MEMECAM_ASSETS_DIR` override the paths (tests, development).
26. **The starter meme set and placeholders** are generated by `scripts/gen_assets.py` from free fonts
    (Ubuntu, Noto Emoji). No third-party meme images are used.
27. **Test photos** come from Wikimedia Commons (NASA, public domain / CC0), see `tests/data/SOURCES.md`.
    The test video was generated for this project.
28. **Developer tool**: `MEMECAM_SCREENSHOT=out.png` saves a window screenshot and exits
    (`MEMECAM_SCREENSHOT_VIEW=library|settings|upload|mini|mini_open|manual|en`,
    `MEMECAM_SCREENSHOT_DELAY=seconds`). This is how the UI was checked without access to the screen.
29. **Project licence** is assumed to be MIT (`LICENSE`); change it if needed.

## Redesign (per `design_handoff_memecam_redesign/`)

30. **The UI was rebuilt from the handoff** in egui: title bar, preview with overlays, Auto/Manual
    bar, sidebar with "Memes" / "Camera & detectors" tabs, "New meme" dialog, УКР/EN language switch.
    Colour tokens and fonts (Onest, JetBrains Mono) come from the handoff. Colours are computed
    exactly from `oklch(...)`; the hex values in the handoff ("≈ #4FD69A") are approximations, so the
    shade differs slightly (accent is `#61DA92`).
31. **The floating mini menu** is a separate native egui window (immediate viewport): frameless,
    transparent, always on top, draggable by ⋮⋮; its position and collapsed/expanded state are
    remembered. In mini mode the main window is hidden (`Visible(false)`) and the UI keeps being
    drawn via `RequestPaintWhileHidden`. It opens from the button, `⌘M` / `Ctrl+M` or the tray.
32. **A "primary" meme per emotion/gesture.** In the design every emotion has a selected meme. In
    Auto mode the selector prefers that meme among equally ranked candidates
    (`LibrarySnapshot::preferred`) instead of picking at random by weight. Priority, weight and
    cooldown from the advanced editor still apply.
33. **12 categories instead of 8.** The design has 8 targets (5 emotions + 3 gestures); the app also
    recognises "Peace", "Fist", "OK" and "Heart", so they appear in the "Gestures" group and in the
    mini menu (a 4×3 grid). Keys `1`–`8` follow the design.
34. **The advanced meme editor is kept** (triggers, playback, chroma key, trim, hotkey): right-click
    a thumbnail → "Edit…", or "Camera & detectors" → "Library". The remaining settings (meme
    appearance, advanced, export/import) are collapsed sections in the settings tab.
35. **The preview shows the whole frame (contain)** instead of cover as in the prototype, so the meme
    in the frame corner is never cropped. The meme is not drawn as a separate card: it is already
    composited into the frame that call participants see.
36. **A new meme's caption becomes its name**; a caption-only meme (no file) cannot be added because
    the app does not render images from text. The prototype's 5 MB limit was not introduced: the app
    accepts videos (limit from settings, 200 MB).
37. **Sensitivity** (40–95%, default 70%) maps to `detection.min_confidence`.
38. **Lock discipline**: never hold a `parking_lot` guard in a `match`/`if let` scrutinee while
    calling code that may lock the same mutex (this caused the Auto → Manual freeze, now fixed).
