# Model licences

All models run locally through ONNX Runtime; frames never leave the computer.
URLs and SHA-256 sums are in `scripts/fetch_models.sh` / `.ps1`.

| File | Task | Source | Licence |
|---|---|---|---|
| `face_detection_yunet_2023mar_dyn.onnx` (committed, derived) | Face detection | [OpenCV Zoo — YuNet](https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet), © 2020 Shiqi Yu. Input made dynamic by `scripts/yunet_dynamic.py` (graph unchanged). | MIT |
| `emotion-ferplus-8-int8.onnx` (committed, derived) | Emotions (8 FER+ classes) | [ONNX Model Zoo — FER+](https://github.com/onnx/models/tree/main/validated/vision/body_analysis/emotion_ferplus), Microsoft FER+. Fully-connected weights quantized to int8 by `scripts/quantize_ferplus.py`. | MIT |
| `palm_detection_mediapipe_2023feb.onnx` (downloaded) | Palm detection | [OpenCV Zoo — MediaPipe palm detection](https://github.com/opencv/opencv_zoo/tree/main/models/palm_detection_mediapipe) (converted from Google MediaPipe) | Apache-2.0 |
| `handpose_estimation_mediapipe_2023feb.onnx` (downloaded) | 21 hand landmarks | [OpenCV Zoo — MediaPipe hand pose](https://github.com/opencv/opencv_zoo/tree/main/models/handpose_estimation_mediapipe) (converted from Google MediaPipe) | Apache-2.0 |

Originals used to produce the derived files (`./scripts/fetch_models.sh --all`):
`face_detection_yunet_2023mar.onnx` (SHA-256 `8f2383e4…52fa4`) and
`emotion-ferplus-8.onnx` (SHA-256 `a2a2ba6a…efa61c`).

All four licences allow redistribution, including in a commercial installer,
provided the licence text / notice is kept. Full texts:

- MIT: https://opensource.org/license/mit
- Apache-2.0: https://www.apache.org/licenses/LICENSE-2.0

## Other bundled third-party material

| Item | Licence |
|---|---|
| `third_party/softcam` (DirectShow virtual camera, incl. Microsoft DirectShow Base Classes) | MIT (`third_party/softcam/LICENSE`) |
| `assets/fonts/Onest-*.ttf` (UI font; static weights instanced from the variable font with fontTools) | SIL OFL 1.1 (`assets/fonts/OFL-Onest.txt`) |
| `assets/fonts/JetBrainsMono-*.ttf` (UI monospace) | SIL OFL 1.1 (`assets/fonts/OFL-JetBrainsMono.txt`) |
| `scripts/fonts/Ubuntu-Light.ttf` (used only to draw the generated starter memes) | Ubuntu Font Licence 1.0 (`scripts/fonts/UFL.txt`) |
| `scripts/fonts/NotoEmoji-Regular.ttf` (same) | SIL OFL 1.1 (`scripts/fonts/OFL.txt`) |
| ONNX Runtime (linked statically) | MIT |
| DirectML.dll (Windows, shipped next to the exe by ONNX Runtime's prebuilt) | Microsoft DirectML redistributable licence |
| Test photos in `tests/data/` | Public domain (NASA) / CC0, see `tests/data/SOURCES.md` |
