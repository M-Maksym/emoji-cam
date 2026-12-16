//! Face / emotion / hand detection.

pub mod emotion;
pub mod face;
pub mod gesture;
pub mod hands;
pub mod runner;
pub mod smoothing;

use serde::{Deserialize, Serialize};

/// Emotions memes can be bound to (FER+ classes are mapped onto these).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Emotion {
    Happy,
    Sad,
    Angry,
    Surprised,
    Neutral,
}

impl Emotion {
    pub const ALL: [Emotion; 5] = [
        Emotion::Happy,
        Emotion::Sad,
        Emotion::Angry,
        Emotion::Surprised,
        Emotion::Neutral,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Option<Emotion> {
        Self::ALL.get(i).copied()
    }

    pub fn icon(self) -> &'static str {
        match self {
            Emotion::Happy => "😀",
            Emotion::Sad => "😢",
            Emotion::Angry => "😠",
            Emotion::Surprised => "😮",
            Emotion::Neutral => "😐",
        }
    }
}

/// Hand gestures recognised from 21 hand landmarks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Gesture {
    ThumbsUp,
    ThumbsDown,
    Peace,
    OpenPalm,
    Fist,
    Ok,
    /// Two hands forming a heart (index tips touch on top, thumb tips below),
    /// or a one-hand "finger heart" (thumb and index tips crossed).
    Heart,
    /// "Scuba cat": one hand on the nose while the other hand waves.
    Scuba,
    /// Praying hands: palms pressed together, fingers up, in front of the face.
    Pray,
}

impl Gesture {
    pub const ALL: [Gesture; 9] = [
        Gesture::ThumbsUp,
        Gesture::ThumbsDown,
        Gesture::Peace,
        Gesture::OpenPalm,
        Gesture::Fist,
        Gesture::Ok,
        Gesture::Heart,
        Gesture::Scuba,
        Gesture::Pray,
    ];

    pub fn icon(self) -> &'static str {
        match self {
            Gesture::ThumbsUp => "👍",
            Gesture::ThumbsDown => "👎",
            Gesture::Peace => "✌",
            Gesture::OpenPalm => "✋",
            Gesture::Fist => "✊",
            Gesture::Ok => "👌",
            Gesture::Heart => "❤",
            Gesture::Scuba => "🐱",
            Gesture::Pray => "🙏",
        }
    }
}

/// Axis-aligned box in pixel coordinates of the source frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl BBox {
    pub fn area(&self) -> f32 {
        self.w.max(0.0) * self.h.max(0.0)
    }

    pub fn iou(&self, o: &BBox) -> f32 {
        let x1 = self.x.max(o.x);
        let y1 = self.y.max(o.y);
        let x2 = (self.x + self.w).min(o.x + o.w);
        let y2 = (self.y + self.h).min(o.y + o.h);
        let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
        let union = self.area() + o.area() - inter;
        if union <= 0.0 {
            0.0
        } else {
            inter / union
        }
    }

    pub fn scaled(&self, s: f32) -> BBox {
        BBox {
            x: self.x * s,
            y: self.y * s,
            w: self.w * s,
            h: self.h * s,
        }
    }
}

/// Greedy non-maximum suppression. `items` are (box, score); returns kept indices
/// sorted by descending score.
pub fn nms(items: &[(BBox, f32)], iou_threshold: f32) -> Vec<usize> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| items[b].1.total_cmp(&items[a].1));
    let mut keep: Vec<usize> = Vec::new();
    for i in order {
        if keep
            .iter()
            .all(|&k| items[k].0.iou(&items[i].0) < iou_threshold)
        {
            keep.push(i);
        }
    }
    keep
}

/// Whether the face detector currently sees a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FacePresence {
    /// Emotion detector off / not yet run.
    #[default]
    Unknown,
    Present,
    /// No face for at least `no_face_hold_ms`.
    Absent,
}

/// Snapshot published by the inference thread.
#[derive(Clone, Debug, Default)]
pub struct DetectionState {
    pub face: Option<BBox>,
    pub presence: FacePresence,
    /// Raw (unsmoothed) probabilities in `Emotion::ALL` order.
    pub emotion_raw: Option<[f32; 5]>,
    /// Smoothed, hysteresis-filtered emotion and its averaged probability.
    pub emotion: Option<(Emotion, f32)>,
    /// Raw per-inference gesture.
    pub gesture_raw: Option<Gesture>,
    /// Debounced gesture (held at least `gesture_hold_ms`).
    pub gesture: Option<Gesture>,
    /// Landmarks of each tracked hand in source-frame pixels (debug overlay).
    pub hand_landmarks: Vec<Vec<[f32; 2]>>,
    pub emotion_error: Option<String>,
    pub gesture_error: Option<String>,
    pub emotions_active: bool,
    pub gestures_active: bool,
}

// ---------------------------------------------------------------------------
// ONNX Runtime helpers

static ORT_ENV: std::sync::OnceLock<Result<ort::environment::Environment, String>> =
    std::sync::OnceLock::new();

fn ort_env() -> anyhow::Result<&'static ort::environment::Environment> {
    ORT_ENV
        .get_or_init(|| {
            ort::init()
                .with_name("memecam")
                .with_telemetry(false)
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| anyhow::anyhow!("ONNX Runtime init failed: {e}"))
}

/// Load a model with the CPU budget from the spec: 2 intra-op threads,
/// 1 inter-op thread, full graph optimisation.
pub fn load_session(path: &std::path::Path) -> anyhow::Result<ort::session::Session> {
    use ort::session::builder::GraphOptimizationLevel;
    use ort::session::Session;
    if !path.is_file() {
        anyhow::bail!(
            "модель не знайдена: {} (запустіть scripts/fetch_models)",
            path.display()
        );
    }
    let env = ort_env()?;
    let e = |e: ort::Error<ort::session::builder::SessionBuilder>| anyhow::anyhow!("{e}");
    let session = Session::builder(env)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        // CPU only: never auto-register CoreML/DirectML etc. (memory, predictability).
        .with_auto_device(ort::session::builder::AutoDevicePolicy::PreferCPU)
        .map_err(e)?
        // No arena / memory pattern: tensors here are small and freed every run;
        // this keeps resident memory flat on 8 GB laptops at negligible speed cost.
        .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
        .map_err(e)?
        .with_memory_pattern(false)
        .map_err(e)?
        // Pre-packing keeps a second, re-laid-out copy of conv/GEMM weights.
        .with_config_entry("session.disable_prepacking", "1")
        .map_err(e)?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(e)?
        .with_intra_threads(2)
        .map_err(e)?
        .with_inter_threads(1)
        .map_err(e)?
        .commit_from_file(path)
        .map_err(|err| anyhow::anyhow!("{}: {err}", path.display()))?;
    Ok(session)
}

pub fn models_dir() -> std::path::PathBuf {
    crate::platform::assets_dir().join("models")
}

/// Sample a rotated square region of an RGB frame with bilinear filtering.
/// `center`/`size` in source pixels, `rotation` in radians (crop "up" points
/// along (sin r, -cos r) in the image). Writes `out_size²` RGB values scaled
/// by `scale` (e.g. 1/255) in HWC order. Pixels outside the frame are 0.
pub fn warp_crop_rgb(
    src: &crate::frame::RgbFrame,
    center: [f32; 2],
    size: f32,
    rotation: f32,
    out_size: usize,
    scale: f32,
    out: &mut [f32],
) {
    let (s, c) = rotation.sin_cos();
    let (w, h) = (src.width as i32, src.height as i32);
    let step = size / out_size as f32;
    for v in 0..out_size {
        let ly = (v as f32 + 0.5) * step - size / 2.0;
        for u in 0..out_size {
            let lx = (u as f32 + 0.5) * step - size / 2.0;
            let x = center[0] + lx * c - ly * s - 0.5;
            let y = center[1] + lx * s + ly * c - 0.5;
            let o = (v * out_size + u) * 3;
            let x0 = x.floor() as i32;
            let y0 = y.floor() as i32;
            if x0 < -1 || y0 < -1 || x0 >= w || y0 >= h {
                out[o] = 0.0;
                out[o + 1] = 0.0;
                out[o + 2] = 0.0;
                continue;
            }
            let fx = x - x0 as f32;
            let fy = y - y0 as f32;
            let px = |xx: i32, yy: i32, ch: usize| -> f32 {
                if xx < 0 || yy < 0 || xx >= w || yy >= h {
                    0.0
                } else {
                    src.data[((yy * w + xx) * 3) as usize + ch] as f32
                }
            };
            for ch in 0..3 {
                let a = px(x0, y0, ch) * (1.0 - fx) + px(x0 + 1, y0, ch) * fx;
                let b = px(x0, y0 + 1, ch) * (1.0 - fx) + px(x0 + 1, y0 + 1, ch) * fx;
                out[o + ch] = (a * (1.0 - fy) + b * fy) * scale;
            }
        }
    }
}

/// Map a point from crop space (pixels of an `out_size` crop) back to the source frame.
pub fn unwarp_point(
    p: [f32; 2],
    center: [f32; 2],
    size: f32,
    rotation: f32,
    out_size: f32,
) -> [f32; 2] {
    let (s, c) = rotation.sin_cos();
    let lx = p[0] / out_size * size - size / 2.0;
    let ly = p[1] / out_size * size - size / 2.0;
    [center[0] + lx * c - ly * s, center[1] + lx * s + ly * c]
}

pub fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-80.0, 80.0)).exp())
}

pub fn normalize_radians(a: f32) -> f32 {
    let two_pi = std::f32::consts::TAU;
    a - two_pi * ((a + std::f32::consts::PI) / two_pi).floor()
}

#[cfg(test)]
mod helper_tests {
    use super::*;
    use crate::frame::RgbFrame;

    #[test]
    fn iou_and_nms() {
        let a = BBox {
            x: 0.0,
            y: 0.0,
            w: 10.0,
            h: 10.0,
        };
        let b = BBox {
            x: 5.0,
            y: 0.0,
            w: 10.0,
            h: 10.0,
        };
        assert!((a.iou(&b) - 50.0 / 150.0).abs() < 1e-5);
        let c = BBox {
            x: 100.0,
            y: 100.0,
            w: 10.0,
            h: 10.0,
        };
        let keep = nms(&[(a, 0.9), (b, 0.8), (c, 0.7)], 0.5);
        assert_eq!(keep, vec![0, 1, 2]);
        let keep = nms(&[(a, 0.9), (b, 0.95), (c, 0.7)], 0.2);
        assert_eq!(keep, vec![1, 2]);
    }

    #[test]
    fn warp_identity_and_unwarp_roundtrip() {
        let mut f = RgbFrame::new(8, 8);
        for y in 0..8u32 {
            for x in 0..8u32 {
                let i = ((y * 8 + x) * 3) as usize;
                f.data[i] = (x * 30) as u8;
                f.data[i + 1] = (y * 30) as u8;
            }
        }
        let mut out = vec![0.0; 8 * 8 * 3];
        warp_crop_rgb(&f, [4.0, 4.0], 8.0, 0.0, 8, 1.0, &mut out);
        assert!((out[(2 * 8 + 3) * 3] - 90.0).abs() < 1e-3);
        assert!((out[(2 * 8 + 3) * 3 + 1] - 60.0).abs() < 1e-3);
        // Unwarp at 90° rotation.
        let r = std::f32::consts::FRAC_PI_2;
        let p = unwarp_point([112.0, 0.0], [100.0, 100.0], 50.0, r, 224.0);
        // crop "up" maps to image +x
        assert!(
            (p[0] - 125.0).abs() < 1e-3 && (p[1] - 100.0).abs() < 1e-3,
            "{p:?}"
        );
    }

    #[test]
    fn radians_normalize() {
        assert!(
            (normalize_radians(3.0 * std::f32::consts::PI) - std::f32::consts::PI).abs() < 1e-4
                || (normalize_radians(3.0 * std::f32::consts::PI) + std::f32::consts::PI).abs()
                    < 1e-4
        );
        assert!((normalize_radians(0.5) - 0.5).abs() < 1e-6);
    }
}
