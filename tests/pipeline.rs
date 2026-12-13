//! Integration tests: real models + FileSource + full pipeline threads.
//! Skipped (with a message) when the ONNX models have not been fetched.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use fast_image_resize::Resizer;
use memecam::config::{Config, DetectionConfig, LibraryConfig};
use memecam::detect::runner::Detectors;
use memecam::detect::{Emotion, Gesture};
use memecam::frame::RgbFrame;
use memecam::memes::model::{Meme, Trigger};
use memecam::memes::{import, LibraryPaths, LibrarySnapshot};
use memecam::pipeline::capture::{CameraSource, FileSource};
use memecam::pipeline::{InputSource, Pipeline, Shared};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn models_present() -> bool {
    let dir = root().join("assets/models");
    let ok = [
        "face_detection_yunet_2023mar_dyn.onnx",
        "emotion-ferplus-8-int8.onnx",
        "palm_detection_mediapipe_2023feb.onnx",
        "handpose_estimation_mediapipe_2023feb.onnx",
    ]
    .iter()
    .all(|f| dir.join(f).is_file());
    if !ok {
        eprintln!("SKIP: models missing, run ./scripts/fetch_models.sh");
    }
    ok
}

fn faces_dir() -> PathBuf {
    root().join("tests/data/faces")
}

#[test]
fn detectors_on_test_photos() {
    if !models_present() {
        return;
    }
    let cfg = DetectionConfig::default();
    let mut det = Detectors::new(&cfg, root().join("assets/models"));
    let mut src = FileSource::open(&faces_dir(), 1280).unwrap().non_realtime();
    let mut frame = RgbFrame::default();

    // 1_smile.jpg: a smiling face → happy.
    src.read(&mut frame).unwrap();
    let mut st = det.process(&frame, &cfg, None);
    for _ in 0..5 {
        st = det.process(&frame, &cfg, None);
    }
    assert!(st.face.is_some(), "face not found");
    let (e, conf) = st.emotion.expect("no emotion");
    assert_eq!(e, Emotion::Happy);
    assert!(conf > 0.6, "confidence {conf}");

    // 2_thumbs_up.jpg: thumbs up gesture (raw, per frame).
    src.read(&mut frame).unwrap();
    let st = det.process(&frame, &cfg, None);
    let st = if st.gesture_raw.is_none() {
        det.process(&frame, &cfg, None)
    } else {
        st
    };
    assert_eq!(st.gesture_raw, Some(Gesture::ThumbsUp));
    assert_eq!(st.hand_landmarks.first().map(|l| l.len()), Some(21));
}

fn build_meme(paths: &LibraryPaths, file: &str, triggers: Vec<Trigger>) -> Meme {
    let src = root().join("assets/default_memes").join(file);
    let template = Meme {
        name: file.into(),
        triggers,
        ..Default::default()
    };
    import::add_file(
        &src,
        Some(template),
        paths,
        &LibraryConfig::default(),
        &AtomicBool::new(false),
        &mut Resizer::new(),
        &mut |_| {},
    )
    .unwrap()
}

fn wait_for(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// Mean absolute difference of the bottom-right quarter vs. the plain camera frame.
fn corner_diff(out: &RgbFrame, cam_out: &RgbFrame) -> f64 {
    let (w, h) = (out.width as usize, out.height as usize);
    let mut sum = 0u64;
    let mut n = 0u64;
    for y in h * 3 / 4..h {
        for x in w * 3 / 4..w {
            let i = (y * w + x) * 3;
            for c in 0..3 {
                sum += (out.data[i + c] as i32 - cam_out.data[i + c] as i32).unsigned_abs() as u64;
                n += 1;
            }
        }
    }
    sum as f64 / n.max(1) as f64
}

#[test]
fn full_pipeline_detects_and_overlays_meme() {
    if !models_present() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let paths = LibraryPaths::new(&tmp.path().join("memes"));
    paths.ensure().unwrap();
    let happy = build_meme(
        &paths,
        "happy.png",
        vec![Trigger::Emotion {
            emotion: Emotion::Happy,
            min_confidence: 0.5,
        }],
    );
    let lib = LibrarySnapshot {
        memes: vec![happy.clone()],
        unavailable: Default::default(),
        cache_dir: paths.cache.clone(),
        revision: 1,
        preferred: Default::default(),
    };

    // Only the smiling photo as "camera".
    let cam_dir = tmp.path().join("cam");
    std::fs::create_dir_all(&cam_dir).unwrap();
    std::fs::copy(faces_dir().join("1_smile.jpg"), cam_dir.join("a.jpg")).unwrap();

    let mut cfg = Config {
        output_width: 640,
        output_height: 360,
        ..Default::default()
    };
    cfg.detection.gestures_enabled = false;
    cfg.overlay.fade_ms = 0;
    let shared = Shared::new(cfg.clone(), lib, root().join("assets"));
    let mut pipeline = Pipeline::start(shared.clone(), InputSource::File(cam_dir.clone())).unwrap();

    // Detection state changes from "nothing" to happy.
    assert!(
        wait_for(Duration::from_secs(20), || matches!(
            shared.detection.load().emotion,
            Some((Emotion::Happy, _))
        )),
        "emotion never became happy: {:?}",
        shared.detection.load()
    );
    // The selector puts the happy meme on air.
    assert!(
        wait_for(Duration::from_secs(5), || shared.on_air.lock().meme
            == Some(happy.id)),
        "meme not on air"
    );

    // The composited preview differs from the bare camera image in the meme corner.
    let mut composed = None;
    assert!(wait_for(Duration::from_secs(5), || {
        composed = shared.preview.lock().clone();
        composed.is_some()
    }));
    std::thread::sleep(Duration::from_millis(300));
    let out = shared.preview.lock().clone().unwrap();
    pipeline.stop();

    // Bare camera frame scaled the same way.
    let mut src = FileSource::open(&cam_dir, 1280).unwrap().non_realtime();
    let mut cam = RgbFrame::default();
    src.read(&mut cam).unwrap();
    let mut bare = RgbFrame::new(640, 360);
    let crop = memecam::imgops::cover_crop(cam.width, cam.height, 640, 360);
    memecam::imgops::resize(
        &mut Resizer::new(),
        &cam.data,
        cam.width,
        cam.height,
        &mut bare.data,
        640,
        360,
        3,
        Some(crop),
        true,
    )
    .unwrap();
    let diff = corner_diff(&out, &bare);
    assert!(
        diff > 30.0,
        "meme corner looks unchanged (mean diff {diff:.1})"
    );
}
