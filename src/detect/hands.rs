//! MediaPipe palm detection + hand landmarks (OpenCV Zoo ONNX exports),
//! with ROI tracking so palm detection runs only ~once a second.

use std::path::Path;

use ort::session::Session;
use ort::value::TensorRef;

use super::{load_session, nms, normalize_radians, sigmoid, unwarp_point, warp_crop_rgb, BBox};
use crate::frame::RgbFrame;

pub const PALM_MODEL: &str = "palm_detection_mediapipe_2023feb.onnx";
pub const HAND_MODEL: &str = "handpose_estimation_mediapipe_2023feb.onnx";
const PALM_INPUT: usize = 192;
const HAND_INPUT: usize = 224;

#[derive(Clone, Debug)]
pub struct Palm {
    pub bbox: BBox,
    pub score: f32,
    /// 7 palm keypoints; 0 = wrist, 2 = middle finger MCP.
    pub keypoints: [[f32; 2]; 7],
}

/// Rotated square region of interest in source-frame pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roi {
    pub center: [f32; 2],
    pub size: f32,
    pub rotation: f32,
}

/// SSD anchors for the 192×192 palm model (strides 8,16,16,16; 2 anchors each).
pub fn palm_anchors() -> Vec<[f32; 2]> {
    let mut a = Vec::with_capacity(2016);
    for (grid, per_cell) in [(24usize, 2usize), (12, 6)] {
        for y in 0..grid {
            for x in 0..grid {
                for _ in 0..per_cell {
                    a.push([
                        (x as f32 + 0.5) / grid as f32,
                        (y as f32 + 0.5) / grid as f32,
                    ]);
                }
            }
        }
    }
    a
}

pub struct PalmDetector {
    session: Session,
    anchors: Vec<[f32; 2]>,
    input: Vec<f32>,
    pub score_threshold: f32,
}

impl PalmDetector {
    pub fn load(models_dir: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            session: load_session(&models_dir.join(PALM_MODEL))?,
            anchors: palm_anchors(),
            input: vec![0.0; PALM_INPUT * PALM_INPUT * 3],
            score_threshold: 0.5,
        })
    }

    /// Palms in `frame` pixel coordinates, best first.
    pub fn detect(&mut self, frame: &RgbFrame) -> anyhow::Result<Vec<Palm>> {
        let (w, h) = (frame.width as f32, frame.height as f32);
        if w < 1.0 || h < 1.0 {
            return Ok(Vec::new());
        }
        // Letterbox: whole frame into a square, centred.
        let side = w.max(h);
        warp_crop_rgb(
            frame,
            [w / 2.0, h / 2.0],
            side,
            0.0,
            PALM_INPUT,
            1.0 / 255.0,
            &mut self.input,
        );
        let tensor =
            TensorRef::from_array_view(([1usize, PALM_INPUT, PALM_INPUT, 3], &self.input[..]))?;
        let outputs = self.session.run(ort::inputs!["input_1" => tensor])?;
        let (_, raw) = outputs[0].try_extract_tensor::<f32>()?;
        let (_, scores) = outputs[1].try_extract_tensor::<f32>()?;
        let n = self.anchors.len().min(scores.len()).min(raw.len() / 18);
        let inp = PALM_INPUT as f32;
        // Map from model input pixels to frame pixels.
        let to_frame = |px: f32, py: f32| -> [f32; 2] {
            [
                px / inp * side + (w - side) / 2.0,
                py / inp * side + (h - side) / 2.0,
            ]
        };
        let mut cands: Vec<(BBox, f32)> = Vec::new();
        let mut kps: Vec<[[f32; 2]; 7]> = Vec::new();
        for i in 0..n {
            let score = sigmoid(scores[i]);
            if score < self.score_threshold {
                continue;
            }
            let r = &raw[i * 18..i * 18 + 18];
            let ax = self.anchors[i][0] * inp;
            let ay = self.anchors[i][1] * inp;
            let (cx, cy, bw, bh) = (ax + r[0], ay + r[1], r[2], r[3]);
            let p0 = to_frame(cx - bw / 2.0, cy - bh / 2.0);
            let p1 = to_frame(cx + bw / 2.0, cy + bh / 2.0);
            let mut k = [[0.0f32; 2]; 7];
            for (j, kp) in k.iter_mut().enumerate() {
                *kp = to_frame(ax + r[4 + 2 * j], ay + r[5 + 2 * j]);
            }
            cands.push((
                BBox {
                    x: p0[0],
                    y: p0[1],
                    w: p1[0] - p0[0],
                    h: p1[1] - p0[1],
                },
                score,
            ));
            kps.push(k);
        }
        let keep = nms(&cands, 0.3);
        Ok(keep
            .into_iter()
            .map(|i| Palm {
                bbox: cands[i].0,
                score: cands[i].1,
                keypoints: kps[i],
            })
            .collect())
    }
}

/// MediaPipe "palm detection → hand rect" (rotation from wrist→middle MCP,
/// shift towards fingers by 0.5·h, scale 2.6, square).
pub fn roi_from_palm(p: &Palm) -> Roi {
    let [x0, y0] = p.keypoints[0];
    let [x1, y1] = p.keypoints[2];
    let rotation = normalize_radians(std::f32::consts::FRAC_PI_2 - (-(y1 - y0)).atan2(x1 - x0));
    let (w, h) = (p.bbox.w, p.bbox.h);
    let (s, c) = rotation.sin_cos();
    let center = [
        p.bbox.x + w / 2.0 + 0.5 * h * s,
        p.bbox.y + h / 2.0 - 0.5 * h * c,
    ];
    Roi {
        center,
        size: w.max(h) * 2.6,
        rotation,
    }
}

/// MediaPipe "hand landmarks → rect" used to track the hand in the next frame.
pub fn roi_from_landmarks(lm: &[[f32; 2]]) -> Roi {
    let x1 = (lm[5][0] + lm[13][0]) / 2.0 * 0.25 + lm[9][0] * 0.75;
    let y1 = (lm[5][1] + lm[13][1]) / 2.0 * 0.25 + lm[9][1] * 0.75;
    let rotation =
        normalize_radians(std::f32::consts::FRAC_PI_2 - (-(y1 - lm[0][1])).atan2(x1 - lm[0][0]));
    let (s, c) = rotation.sin_cos();
    let idx = [0usize, 1, 2, 3, 5, 6, 9, 10, 13, 14, 17, 18];
    // Axis-aligned bbox in the rotated frame.
    let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &i in &idx {
        let [x, y] = lm[i];
        let rx = x * c + y * s;
        let ry = -x * s + y * c;
        minx = minx.min(rx);
        maxx = maxx.max(rx);
        miny = miny.min(ry);
        maxy = maxy.max(ry);
    }
    let (rcx, rcy) = ((minx + maxx) / 2.0, (miny + maxy) / 2.0);
    let (w, h) = (maxx - minx, maxy - miny);
    // Back to image coordinates, then shift by -0.1·h along the hand's up axis.
    let cx = rcx * c - rcy * s;
    let cy = rcx * s + rcy * c;
    let shift = -0.1 * h;
    let center = [cx - shift * s, cy + shift * c];
    Roi {
        center,
        size: w.max(h) * 2.0,
        rotation,
    }
}

pub struct HandLandmarker {
    session: Session,
    input: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct HandResult {
    /// 21 landmarks in source-frame pixels.
    pub landmarks: Vec<[f32; 2]>,
    pub presence: f32,
}

impl HandLandmarker {
    pub fn load(models_dir: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            session: load_session(&models_dir.join(HAND_MODEL))?,
            input: vec![0.0; HAND_INPUT * HAND_INPUT * 3],
        })
    }

    pub fn run(&mut self, frame: &RgbFrame, roi: Roi) -> anyhow::Result<HandResult> {
        warp_crop_rgb(
            frame,
            roi.center,
            roi.size,
            roi.rotation,
            HAND_INPUT,
            1.0 / 255.0,
            &mut self.input,
        );
        let tensor =
            TensorRef::from_array_view(([1usize, HAND_INPUT, HAND_INPUT, 3], &self.input[..]))?;
        let outputs = self.session.run(ort::inputs!["input_1" => tensor])?;
        let (_, lm) = outputs[0].try_extract_tensor::<f32>()?;
        let (_, conf) = outputs[1].try_extract_tensor::<f32>()?;
        let c = conf.first().copied().unwrap_or(0.0);
        let presence = if (0.0..=1.0).contains(&c) {
            c
        } else {
            sigmoid(c)
        };
        let landmarks = lm
            .as_chunks::<3>()
            .0
            .iter()
            .take(21)
            .map(|p| {
                unwarp_point(
                    [p[0], p[1]],
                    roi.center,
                    roi.size,
                    roi.rotation,
                    HAND_INPUT as f32,
                )
            })
            .collect();
        Ok(HandResult {
            landmarks,
            presence,
        })
    }
}

/// Palm detection + landmark tracking state machine.
/// Up to this many hands are tracked (two are needed for the "heart" gesture).
pub const MAX_HANDS: usize = 2;

pub struct HandTracker {
    pub palm: PalmDetector,
    pub landmarker: HandLandmarker,
    rois: Vec<Roi>,
    runs_since_palm: u32,
}

impl HandTracker {
    pub fn load(models_dir: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            palm: PalmDetector::load(models_dir)?,
            landmarker: HandLandmarker::load(models_dir)?,
            rois: Vec::new(),
            runs_since_palm: 0,
        })
    }

    pub fn reset(&mut self) {
        self.rois.clear();
    }

    /// `analysis` is a downscaled copy of `full`; palm detection runs on the
    /// small frame only when no hand is tracked or every `redetect_every` runs
    /// (~1 s, also picks up a second hand); landmarks run on the full frame
    /// for each tracked hand.
    pub fn process(
        &mut self,
        analysis: &RgbFrame,
        full: &RgbFrame,
        redetect_every: u32,
    ) -> anyhow::Result<Vec<HandResult>> {
        let need_palm = self.rois.is_empty() || self.runs_since_palm >= redetect_every;
        if need_palm {
            self.runs_since_palm = 0;
            let palms = self.palm.detect(analysis)?;
            let s = full.width as f32 / analysis.width.max(1) as f32;
            let mut rois: Vec<Roi> = palms
                .iter()
                .map(|p| {
                    let mut r = roi_from_palm(p);
                    r.center = [r.center[0] * s, r.center[1] * s];
                    r.size *= s;
                    r
                })
                .collect();
            // Keep already-tracked hands that palm detection missed this time.
            for t in &self.rois {
                if !rois.iter().any(|r| same_hand(r, t)) {
                    rois.push(*t);
                }
            }
            rois.truncate(MAX_HANDS);
            self.rois = rois;
        } else {
            self.runs_since_palm += 1;
        }
        let mut results = Vec::new();
        let mut next = Vec::new();
        for roi in std::mem::take(&mut self.rois) {
            let res = self.landmarker.run(full, roi)?;
            if res.presence < 0.5 {
                continue;
            }
            let r = roi_from_landmarks(&res.landmarks);
            if next.iter().any(|n| same_hand(n, &r)) {
                continue; // two ROIs converged on the same hand
            }
            next.push(r);
            results.push(res);
        }
        self.rois = next;
        Ok(results)
    }
}

fn same_hand(a: &Roi, b: &Roi) -> bool {
    let d = ((a.center[0] - b.center[0]).powi(2) + (a.center[1] - b.center[1]).powi(2)).sqrt();
    d < a.size.min(b.size) * 0.35
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_count() {
        let a = palm_anchors();
        assert_eq!(a.len(), 2016);
        assert_eq!(a[0], [0.5 / 24.0, 0.5 / 24.0]);
        assert_eq!(a[1], a[0]);
        assert_eq!(a[1152], [0.5 / 12.0, 0.5 / 12.0]);
    }

    #[test]
    fn upright_palm_roi_extends_upwards() {
        let p = Palm {
            bbox: BBox {
                x: 100.0,
                y: 100.0,
                w: 50.0,
                h: 50.0,
            },
            score: 0.9,
            keypoints: [
                [125.0, 150.0],
                [0.0; 2],
                [125.0, 110.0],
                [0.0; 2],
                [0.0; 2],
                [0.0; 2],
                [0.0; 2],
            ],
        };
        let r = roi_from_palm(&p);
        assert!(r.rotation.abs() < 1e-4);
        assert!((r.center[0] - 125.0).abs() < 1e-3);
        assert!((r.center[1] - 100.0).abs() < 1e-3, "{:?}", r.center);
        assert!((r.size - 130.0).abs() < 1e-3);
    }

    #[test]
    fn sideways_palm_rotation() {
        // Fingers pointing right: middle MCP right of wrist.
        let p = Palm {
            bbox: BBox {
                x: 100.0,
                y: 100.0,
                w: 40.0,
                h: 40.0,
            },
            score: 0.9,
            keypoints: [
                [100.0, 120.0],
                [0.0; 2],
                [140.0, 120.0],
                [0.0; 2],
                [0.0; 2],
                [0.0; 2],
                [0.0; 2],
            ],
        };
        let r = roi_from_palm(&p);
        assert!((r.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert!(r.center[0] > 120.0, "shift towards fingers: {:?}", r.center);
    }

    #[test]
    fn landmarks_roi_is_centred_on_hand() {
        let lm = crate::detect::gesture::tests::synth_hand(
            true,
            true,
            true,
            true,
            crate::detect::gesture::tests::ThumbPose::Side,
            0.0,
        );
        let r = roi_from_landmarks(&lm);
        assert!(r.rotation.abs() < 0.2);
        assert!((r.center[0] - 300.0).abs() < 40.0);
        assert!(r.size > 100.0);
    }
}
