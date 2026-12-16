//! Inference thread: runs detectors at `rate_hz` on the newest camera frame,
//! applies smoothing and publishes [`DetectionState`].
//!
//! Models are loaded lazily when a detector is enabled and dropped (freeing
//! their memory) when it is disabled. With both detectors off the thread sleeps.

use std::sync::Arc;
use std::time::{Duration, Instant};

use fast_image_resize::Resizer;

use super::emotion::EmotionClassifier;
use super::face::{self, FaceDetector};
use super::gesture;
use super::hands::HandTracker;
use super::smoothing::{EmotionSmoother, GestureDebouncer, PresenceTracker};
use super::{DetectionState, FacePresence, Gesture};
use crate::config::DetectionConfig;
use crate::frame::RgbFrame;
use crate::imgops;
use crate::pipeline::Shared;
use crate::stats::FpsCounter;

/// The emotion classifier (the most expensive model) runs at most 5 Hz;
/// face detection / presence keep running at `rate_hz`.
const MIN_EMOTION_INTERVAL_MS: u64 = 190;

enum Slot<T> {
    Unloaded,
    Loaded(T),
    Failed(String),
}

impl<T> Slot<T> {
    fn get_or_load(&mut self, load: impl FnOnce() -> anyhow::Result<T>) -> Result<&mut T, String> {
        if let Slot::Unloaded = self {
            *self = match load() {
                Ok(v) => Slot::Loaded(v),
                Err(e) => {
                    tracing::error!("model load failed: {e:#}");
                    Slot::Failed(format!("{e:#}"))
                }
            };
        }
        match self {
            Slot::Loaded(v) => Ok(v),
            Slot::Failed(e) => Err(e.clone()),
            Slot::Unloaded => Err("not loaded".into()),
        }
    }
    fn unload(&mut self) {
        if !matches!(self, Slot::Unloaded) {
            *self = Slot::Unloaded;
        }
    }
}

struct FaceModels {
    detector: FaceDetector,
    classifier: EmotionClassifier,
}

/// How long a nose position stays usable after the face was last detected.
const NOSE_MEMORY_MS: u64 = 1500;

/// All detection state that lives on the inference thread.
pub struct Detectors {
    face: Slot<FaceModels>,
    hands: Slot<HandTracker>,
    smoother: EmotionSmoother,
    gestures: GestureDebouncer,
    scuba: gesture::ScubaTracker,
    /// Last seen nose tip + face width (source-frame px) and when.
    last_nose: Option<([f32; 2], f32, u64)>,
    presence: PresenceTracker,
    resizer: Resizer,
    analysis: RgbFrame,
    epoch: Instant,
    models_dir: std::path::PathBuf,
    last_emotion_ms: Option<u64>,
}

impl Detectors {
    pub fn new(cfg: &DetectionConfig, models_dir: std::path::PathBuf) -> Self {
        Self {
            face: Slot::Unloaded,
            hands: Slot::Unloaded,
            smoother: EmotionSmoother::new(
                cfg.smoothing_window,
                cfg.min_confidence,
                cfg.switch_margin,
            ),
            gestures: GestureDebouncer::new(cfg.gesture_hold_ms),
            scuba: gesture::ScubaTracker::default(),
            last_nose: None,
            presence: PresenceTracker::new(cfg.no_face_hold_ms),
            resizer: Resizer::new(),
            analysis: RgbFrame::default(),
            epoch: Instant::now(),
            models_dir,
            last_emotion_ms: None,
        }
    }

    /// Drop models of disabled detectors.
    pub fn apply_enabled(&mut self, cfg: &DetectionConfig) {
        if !cfg.emotions_enabled {
            if matches!(self.face, Slot::Loaded(_)) {
                tracing::info!("emotion detector disabled: unloading models");
            }
            self.face.unload();
            self.smoother.reset();
            self.presence = PresenceTracker::new(cfg.no_face_hold_ms);
        }
        if !cfg.gestures_enabled {
            if matches!(self.hands, Slot::Loaded(_)) {
                tracing::info!("gesture detector disabled: unloading models");
            }
            self.hands.unload();
            self.gestures.reset();
            self.scuba.reset();
        }
        self.smoother
            .set_params(cfg.smoothing_window, cfg.min_confidence, cfg.switch_margin);
        self.gestures.set_hold_ms(cfg.gesture_hold_ms);
        self.presence.set_hold_ms(cfg.no_face_hold_ms);
    }

    /// Run enabled detectors on one frame.
    pub fn process(
        &mut self,
        frame: &RgbFrame,
        cfg: &DetectionConfig,
        stats: Option<&crate::stats::Stats>,
    ) -> DetectionState {
        let now_ms = self.epoch.elapsed().as_millis() as u64;
        let mut st = DetectionState {
            emotions_active: cfg.emotions_enabled,
            gestures_active: cfg.gestures_enabled,
            ..Default::default()
        };
        let t = Instant::now();
        let (aw, ah) = imgops::fit_within(frame.width, frame.height, cfg.analysis_width);
        self.analysis.reshape(aw, ah);
        if (aw, ah) == (frame.width, frame.height) {
            self.analysis.data.copy_from_slice(&frame.data);
        } else if let Err(e) = imgops::resize(
            &mut self.resizer,
            &frame.data,
            frame.width,
            frame.height,
            &mut self.analysis.data,
            aw,
            ah,
            3,
            None,
            true,
        ) {
            tracing::warn!("analysis resize failed: {e}");
            return st;
        }
        if let Some(s) = stats {
            s.record("det_downscale", t.elapsed());
        }
        let scale = frame.width as f32 / aw.max(1) as f32;

        if cfg.emotions_enabled {
            let dir = self.models_dir.clone();
            match self.face.get_or_load(|| {
                Ok(FaceModels {
                    detector: FaceDetector::load(&dir)?,
                    classifier: EmotionClassifier::load(&dir)?,
                })
            }) {
                Ok(models) => {
                    let t = Instant::now();
                    let faces = models.detector.detect(&self.analysis);
                    if let Some(s) = stats {
                        s.record("det_face", t.elapsed());
                    }
                    match faces {
                        Ok(faces) => {
                            let largest = face::largest(&faces);
                            if let Some(f) = largest {
                                // YuNet landmarks: eyes, nose tip, mouth corners.
                                let n = f.landmarks[2];
                                self.last_nose =
                                    Some(([n[0] * scale, n[1] * scale], f.bbox.w * scale, now_ms));
                            }
                            let best = largest.map(|f| f.bbox.scaled(scale));
                            st.face = best;
                            st.presence = self.presence.push(best.is_some(), now_ms);
                            let emotion_due = self
                                .last_emotion_ms
                                .map(|t| now_ms.saturating_sub(t) >= MIN_EMOTION_INTERVAL_MS)
                                .unwrap_or(true);
                            if let (Some(_), false) = (best, emotion_due) {
                                // Between classifier runs: keep the smoothed result.
                                st.emotion = self
                                    .smoother
                                    .current()
                                    .map(|e| (e, self.smoother.average()[e.index()]));
                            } else if let Some(bbox) = best {
                                self.last_emotion_ms = Some(now_ms);
                                let t = Instant::now();
                                match models.classifier.classify(frame, bbox) {
                                    Ok(p) => {
                                        st.emotion_raw = Some(p);
                                        st.emotion = self.smoother.push(p);
                                    }
                                    Err(e) => st.emotion_error = Some(format!("{e:#}")),
                                }
                                if let Some(s) = stats {
                                    s.record("det_emotion", t.elapsed());
                                }
                            } else if st.presence == FacePresence::Absent {
                                self.smoother.reset();
                            } else {
                                // Briefly lost: keep the last smoothed emotion.
                                st.emotion = self
                                    .smoother
                                    .current()
                                    .map(|e| (e, self.smoother.average()[e.index()]));
                            }
                        }
                        Err(e) => st.emotion_error = Some(format!("{e:#}")),
                    }
                }
                Err(e) => {
                    st.emotion_error = Some(e);
                    st.emotions_active = false;
                }
            }
        }

        if cfg.gestures_enabled {
            let dir = self.models_dir.clone();
            match self.hands.get_or_load(|| HandTracker::load(&dir)) {
                Ok(tracker) => {
                    let t = Instant::now();
                    let redetect = cfg.rate_hz.max(1);
                    match tracker.process(&self.analysis, frame, redetect) {
                        Ok(hands) => {
                            let lms: Vec<Vec<[f32; 2]>> =
                                hands.into_iter().map(|h| h.landmarks).collect();
                            // A hand over the nose can hide the face for a moment:
                            // keep using the last nose position for a while.
                            let nose = self
                                .last_nose
                                .filter(|(_, _, t)| now_ms.saturating_sub(*t) <= NOSE_MEMORY_MS)
                                .map(|(p, w, _)| (p, w));
                            // Praying hands sit at the nose too, so check them
                            // before "scuba" (hand on nose + wave).
                            let scuba = self.scuba.update(&lms, nose, now_ms);
                            let raw = if gesture::classify_pray_hands(&lms, nose) {
                                Some(Gesture::Pray)
                            } else if scuba {
                                Some(Gesture::Scuba)
                            } else {
                                gesture::classify_hands(&lms)
                            };
                            st.gesture_raw = raw;
                            st.gesture = self.gestures.push(raw, now_ms);
                            st.hand_landmarks = lms;
                        }
                        Err(e) => st.gesture_error = Some(format!("{e:#}")),
                    }
                    if let Some(s) = stats {
                        s.record("det_hands", t.elapsed());
                    }
                }
                Err(e) => {
                    st.gesture_error = Some(e);
                    st.gestures_active = false;
                }
            }
        }
        st
    }
}

/// Inference thread entry point.
pub fn run(shared: Arc<Shared>) {
    let cfg0 = shared.config.load_full();
    let mut det = Detectors::new(&cfg0.detection, super::models_dir());
    let mut last_seq = 0u64;
    let mut next = Instant::now();
    let mut fps = FpsCounter::default();
    let mut idle_published = false;
    while shared.running() {
        let cfg = shared.config.load_full();
        let dc = &cfg.detection;
        det.apply_enabled(dc);
        if !dc.emotions_enabled && !dc.gestures_enabled {
            if !idle_published {
                shared.detection.store(Arc::new(DetectionState::default()));
                shared.stats.set_det_fps(0.0);
                idle_published = true;
            }
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        idle_published = false;
        let interval = Duration::from_secs_f64(1.0 / dc.rate_hz.clamp(1, 30) as f64);
        let now = Instant::now();
        if now < next {
            std::thread::sleep((next - now).min(Duration::from_millis(100)));
            continue;
        }
        next = (next + interval).max(now);
        let Some(frame) = shared.latest.load_full() else {
            continue;
        };
        if frame.seq == last_seq {
            continue;
        }
        last_seq = frame.seq;
        let t = Instant::now();
        let state = det.process(&frame.frame, dc, Some(&shared.stats));
        shared.stats.record("det_total", t.elapsed());
        shared.detection.store(Arc::new(state));
        shared.stats.set_det_fps(fps.tick());
    }
}
