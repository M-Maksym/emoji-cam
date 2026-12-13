//! FER+ emotion classifier (ONNX Model Zoo `emotion-ferplus-8.onnx`).
//! Input 1×1×64×64 grayscale 0..255; output 8 logits:
//! neutral, happiness, surprise, sadness, anger, disgust, fear, contempt.

use std::path::Path;

use ort::session::Session;
use ort::value::TensorRef;

use super::{load_session, BBox, Emotion};
use crate::frame::RgbFrame;

pub const MODEL_FILE: &str = "emotion-ferplus-8-int8.onnx";
const SIZE: usize = 64;

pub struct EmotionClassifier {
    session: Session,
    input: Vec<f32>,
}

/// Softmax over FER+ logits, folded into the app's 5 emotions (`Emotion::ALL` order).
pub fn map_ferplus(logits: &[f32]) -> [f32; 5] {
    let max = logits.iter().copied().fold(f32::MIN, f32::max);
    let exps: Vec<f32> = logits.iter().map(|l| (l - max).exp()).collect();
    let sum: f32 = exps.iter().sum::<f32>().max(1e-9);
    let p: Vec<f32> = exps.iter().map(|e| e / sum).collect();
    let get = |i: usize| p.get(i).copied().unwrap_or(0.0);
    let mut out = [0.0f32; 5];
    out[Emotion::Happy.index()] = get(1);
    out[Emotion::Sad.index()] = get(3);
    out[Emotion::Angry.index()] = get(4) + get(5) + get(7);
    out[Emotion::Surprised.index()] = get(2) + get(6);
    out[Emotion::Neutral.index()] = get(0);
    out
}

impl EmotionClassifier {
    pub fn load(models_dir: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            session: load_session(&models_dir.join(MODEL_FILE))?,
            input: vec![0.0; SIZE * SIZE],
        })
    }

    /// Classify the face inside `face` (frame pixel coordinates).
    pub fn classify(&mut self, frame: &RgbFrame, face: BBox) -> anyhow::Result<[f32; 5]> {
        // Square crop slightly larger than the detector box (FER+ faces include the chin/forehead).
        let side = face.w.max(face.h) * 1.15;
        let cx = face.x + face.w / 2.0;
        let cy = face.y + face.h / 2.0;
        let mut rgb = vec![0.0f32; SIZE * SIZE * 3];
        super::warp_crop_rgb(frame, [cx, cy], side, 0.0, SIZE, 1.0, &mut rgb);
        for (i, px) in rgb.as_chunks::<3>().0.iter().enumerate() {
            self.input[i] = 0.299 * px[0] + 0.587 * px[1] + 0.114 * px[2];
        }
        let tensor = TensorRef::from_array_view(([1usize, 1, SIZE, SIZE], &self.input[..]))?;
        let outputs = self.session.run(ort::inputs!["Input3" => tensor])?;
        let (_, logits) = outputs[0].try_extract_tensor::<f32>()?;
        Ok(map_ferplus(logits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_sums_to_one_and_folds_classes() {
        let logits = [0.0, 5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let p = map_ferplus(&logits);
        assert!((p.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(p[Emotion::Happy.index()] > 0.9);
        let logits = [0.0, 0.0, 0.0, 0.0, 3.0, 3.0, 0.0, 3.0];
        let p = map_ferplus(&logits);
        assert!(p[Emotion::Angry.index()] > 0.85);
        let logits = [0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 4.0, 0.0];
        assert!(map_ferplus(&logits)[Emotion::Surprised.index()] > 0.9);
    }
}
