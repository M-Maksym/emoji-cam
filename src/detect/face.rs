//! YuNet face detector (OpenCV Zoo `face_detection_yunet_2023mar.onnx`, with
//! the input made dynamic by `scripts/yunet_dynamic.py`).
//! BGR input 0..255 (no normalisation), any size that is a multiple of 32;
//! outputs per stride (8/16/32): cls, obj, bbox (cx,cy,log w,log h), 5 keypoints.

use std::path::Path;

use fast_image_resize::Resizer;
use ort::session::Session;
use ort::value::TensorRef;

use super::{load_session, nms, BBox};
use crate::frame::RgbFrame;
use crate::imgops;

pub const MODEL_FILE: &str = "face_detection_yunet_2023mar_dyn.onnx";
/// Longer side of the network input. 320 is plenty for webcam faces (≥ ~20 px).
pub const DEFAULT_INPUT_SIDE: usize = 320;
const STRIDES: [usize; 3] = [8, 16, 32];

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub bbox: BBox,
    pub score: f32,
    pub landmarks: [[f32; 2]; 5],
}

pub struct FaceDetector {
    session: Session,
    input: Vec<f32>,
    resized: Vec<u8>,
    resizer: Resizer,
    pub score_threshold: f32,
    pub input_side: usize,
}

impl FaceDetector {
    pub fn load(models_dir: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            session: load_session(&models_dir.join(MODEL_FILE))?,
            input: Vec::new(),
            resized: Vec::new(),
            resizer: Resizer::new(),
            score_threshold: 0.7,
            input_side: DEFAULT_INPUT_SIDE,
        })
    }

    /// Detect faces; boxes are in `frame` pixel coordinates, sorted by score.
    pub fn detect(&mut self, frame: &RgbFrame) -> anyhow::Result<Vec<Face>> {
        let (w, h) = (frame.width as usize, frame.height as usize);
        if w == 0 || h == 0 {
            return Ok(Vec::new());
        }
        let side = self.input_side.max(32);
        let scale = side as f32 / w.max(h) as f32;
        let (rw, rh) = (
            ((w as f32 * scale).round() as usize).clamp(1, side),
            ((h as f32 * scale).round() as usize).clamp(1, side),
        );
        // Pad to multiples of 32 (the largest stride).
        let (pw, ph) = (rw.div_ceil(32) * 32, rh.div_ceil(32) * 32);
        let src: &[u8] = if (rw, rh) == (w, h) {
            &frame.data
        } else {
            self.resized.resize(rw * rh * 3, 0);
            imgops::resize(
                &mut self.resizer,
                &frame.data,
                w as u32,
                h as u32,
                &mut self.resized,
                rw as u32,
                rh as u32,
                3,
                None,
                true,
            )?;
            &self.resized
        };
        // NCHW, BGR, zero padding right/bottom.
        self.input.clear();
        self.input.resize(3 * pw * ph, 0.0);
        let plane = pw * ph;
        for y in 0..rh {
            for x in 0..rw {
                let s = (y * rw + x) * 3;
                let d = y * pw + x;
                self.input[d] = src[s + 2] as f32;
                self.input[plane + d] = src[s + 1] as f32;
                self.input[2 * plane + d] = src[s] as f32;
            }
        }
        let tensor = TensorRef::from_array_view(([1usize, 3, ph, pw], &self.input[..]))?;
        let outputs = self.session.run(ort::inputs!["input" => tensor])?;
        let mut cands: Vec<(BBox, f32)> = Vec::new();
        let mut kps_all: Vec<[[f32; 2]; 5]> = Vec::new();
        for s in STRIDES {
            let (_, cls) = outputs[format!("cls_{s}").as_str()].try_extract_tensor::<f32>()?;
            let (_, obj) = outputs[format!("obj_{s}").as_str()].try_extract_tensor::<f32>()?;
            let (_, bbox) = outputs[format!("bbox_{s}").as_str()].try_extract_tensor::<f32>()?;
            let (_, kps) = outputs[format!("kps_{s}").as_str()].try_extract_tensor::<f32>()?;
            let cols = pw / s;
            let rows = ph / s;
            for idx in 0..(rows * cols).min(cls.len()) {
                let score = (cls[idx].clamp(0.0, 1.0) * obj[idx].clamp(0.0, 1.0)).sqrt();
                if score < self.score_threshold {
                    continue;
                }
                let (r, c) = ((idx / cols) as f32, (idx % cols) as f32);
                let sf = s as f32;
                let b = &bbox[idx * 4..idx * 4 + 4];
                let cx = (c + b[0]) * sf;
                let cy = (r + b[1]) * sf;
                let bw = b[2].exp() * sf;
                let bh = b[3].exp() * sf;
                let k = &kps[idx * 10..idx * 10 + 10];
                let mut lm = [[0.0f32; 2]; 5];
                for (n, p) in lm.iter_mut().enumerate() {
                    *p = [(k[2 * n] + c) * sf / scale, (k[2 * n + 1] + r) * sf / scale];
                }
                cands.push((
                    BBox {
                        x: (cx - bw / 2.0) / scale,
                        y: (cy - bh / 2.0) / scale,
                        w: bw / scale,
                        h: bh / scale,
                    },
                    score,
                ));
                kps_all.push(lm);
            }
        }
        let keep = nms(&cands, 0.3);
        Ok(keep
            .into_iter()
            .map(|i| Face {
                bbox: cands[i].0,
                score: cands[i].1,
                landmarks: kps_all[i],
            })
            .collect())
    }
}

/// Largest face (the person closest to the camera).
pub fn largest(faces: &[Face]) -> Option<&Face> {
    faces
        .iter()
        .max_by(|a, b| a.bbox.area().total_cmp(&b.bbox.area()))
}
