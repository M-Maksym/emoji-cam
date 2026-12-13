//! Run the detectors on still images: `cargo run --release --example detect_image -- a.jpg b.png`
use memecam::config::DetectionConfig;
use memecam::detect::runner::Detectors;
use memecam::frame::RgbFrame;

fn main() -> anyhow::Result<()> {
    let cfg = DetectionConfig::default();
    let mut det = Detectors::new(&cfg, memecam::detect::models_dir());
    for path in std::env::args().skip(1) {
        let img = image::open(&path)?.to_rgba8();
        let frame = RgbFrame::from_rgba(&img);
        let mut st = Default::default();
        let t = std::time::Instant::now();
        for _ in 0..8 {
            st = det.process(&frame, &cfg, None);
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / 8.0;
        let st: memecam::detect::DetectionState = st;
        println!("{path}: {}x{} ({ms:.1} ms/run)", frame.width, frame.height);
        println!("  face: {:?}", st.face);
        if let Some(p) = st.emotion_raw {
            println!(
                "  raw emotions [happy sad angry surprised neutral]: {:.2?}",
                p
            );
        }
        println!(
            "  emotion: {:?}  gesture raw: {:?}  gesture: {:?}",
            st.emotion, st.gesture_raw, st.gesture
        );
        if let Some(lm) = &st.hand_landmarks {
            println!(
                "  hand wrist {:?} thumb tip {:?} index tip {:?}",
                lm[0], lm[4], lm[8]
            );
        }
        if st.emotion_error.is_some() || st.gesture_error.is_some() {
            println!("  errors: {:?} {:?}", st.emotion_error, st.gesture_error);
        }
    }
    Ok(())
}
