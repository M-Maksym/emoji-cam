//! `--bench-overlay`: headless timing of the per-frame hot path
//! (camera downscale + meme compositing + selector), no camera or GPU needed.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use fast_image_resize::Resizer;

use super::{CameraStatus, CompositorState};
use crate::config::{Config, LibraryConfig};
use crate::detect::{DetectionState, Emotion, FacePresence};
use crate::frame::{PooledFrame, RgbFrame};
use crate::memes::model::{Meme, Trigger};
use crate::memes::{import, LibraryPaths, LibrarySnapshot};
use crate::selector::{Selector, SelectorInput};

pub fn run_overlay_bench() -> anyhow::Result<()> {
    let tmp = std::env::temp_dir().join(format!("memecam-bench-{}", std::process::id()));
    let paths = LibraryPaths::new(&tmp);
    paths.ensure()?;
    let assets = crate::platform::assets_dir();
    let cfg = Config::default();
    let cancel = AtomicBool::new(false);
    let mut resizer = Resizer::new();
    let mut memes = Vec::new();
    for (file, emotion) in [
        ("happy.png", Emotion::Happy),
        ("surprised.gif", Emotion::Surprised),
    ] {
        let template = Meme {
            triggers: vec![Trigger::Emotion {
                emotion,
                min_confidence: 0.5,
            }],
            ..Default::default()
        };
        let m = import::add_file(
            &assets.join("default_memes").join(file),
            Some(template),
            &paths,
            &LibraryConfig::default(),
            &cancel,
            &mut resizer,
            &mut |_| {},
        )?;
        memes.push(m);
    }
    let lib = LibrarySnapshot {
        memes,
        unavailable: Default::default(),
        cache_dir: paths.cache.clone(),
        revision: 1,
        preferred: Default::default(),
    };

    // Synthetic 1280×720 camera frame with some texture.
    let mut cam = RgbFrame::new(1280, 720);
    for (i, px) in cam.data.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let (x, y) = (i % 1280, i / 1280);
        px.copy_from_slice(&[(x / 5) as u8, (y / 3) as u8, ((x + y) / 8) as u8]);
    }
    let mut state = CompositorState::new(&assets);
    let mut selector = Selector::new(1);
    let frames = 600u32;
    let mut t_compose = Duration::ZERO;
    let mut t_select = Duration::ZERO;
    let epoch = Instant::now();
    for i in 0..frames {
        let emotion = if (i / 90) % 2 == 0 {
            Emotion::Happy
        } else {
            Emotion::Surprised
        };
        let det = DetectionState {
            emotion: Some((emotion, 0.9)),
            presence: FacePresence::Present,
            ..Default::default()
        };
        let now = epoch + Duration::from_millis(i as u64 * 33);
        let t = Instant::now();
        let sel = selector.tick(&SelectorInput {
            now_ms: i as u64 * 33,
            detection: &det,
            memes: &lib.memes,
            unavailable: &lib.unavailable,
            min_display_ms: cfg.detection.min_display_ms,
            show_on_neutral: false,
            preferred: &lib.preferred,
        });
        t_select += t.elapsed();
        let frame = PooledFrame::unpooled(cam.clone(), i as u64 + 1);
        let t = Instant::now();
        let out = state.render(
            Some(&frame),
            &CameraStatus::Live("bench".into()),
            &cfg,
            &lib,
            &sel,
            now,
        );
        std::hint::black_box(out.data[0]);
        t_compose += t.elapsed();
    }
    let _ = std::fs::remove_dir_all(&tmp);
    let per = |d: Duration| d.as_secs_f64() * 1000.0 / frames as f64;
    println!("frames: {frames} @ 1280x720");
    println!(
        "compose (camera scale + meme blend): {:.3} ms/frame",
        per(t_compose)
    );
    println!(
        "selector:                           {:.4} ms/frame",
        per(t_select)
    );
    println!(
        "budget at 30 fps: 33.3 ms/frame → compose uses {:.1}% of one core",
        per(t_compose) / 33.3 * 100.0
    );
    Ok(())
}
