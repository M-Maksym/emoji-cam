//! Rule-based gesture classification from 21 MediaPipe hand landmarks.
//!
//! Landmarks are in image coordinates (x right, y **down**). Index layout:
//! 0 wrist; thumb 1-4; index 5-8; middle 9-12; ring 13-16; pinky 17-20
//! (each finger: MCP, PIP, DIP, TIP; thumb: CMC, MCP, IP, TIP).

use super::Gesture;

pub type Pt = [f32; 2];

const WRIST: usize = 0;
const THUMB: [usize; 4] = [1, 2, 3, 4];
const FINGERS: [[usize; 4]; 4] = [
    [5, 6, 7, 8],
    [9, 10, 11, 12],
    [13, 14, 15, 16],
    [17, 18, 19, 20],
];

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: Pt, b: Pt) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: Pt) -> f32 {
    dot(a, a).sqrt()
}
fn dist(a: Pt, b: Pt) -> f32 {
    len(sub(a, b))
}
fn cos_between(a: Pt, b: Pt) -> f32 {
    let l = len(a) * len(b);
    if l <= f32::EPSILON {
        0.0
    } else {
        dot(a, b) / l
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FingerState {
    Extended,
    Curled,
    Unclear,
}

/// Per-finger state for index..pinky.
pub fn finger_state(lm: &[Pt], f: [usize; 4]) -> FingerState {
    let wrist = lm[WRIST];
    let [mcp, pip, dip, tip] = f.map(|i| lm[i]);
    let straight = cos_between(sub(pip, mcp), sub(tip, pip)) > 0.6
        && cos_between(sub(dip, pip), sub(tip, dip)) > 0.4;
    let tip_far = dist(tip, wrist) > dist(pip, wrist) * 1.1;
    if straight && tip_far {
        FingerState::Extended
    } else if dist(tip, wrist) < dist(pip, wrist) * 1.05
        || dist(tip, wrist) < dist(mcp, wrist) * 1.2
    {
        FingerState::Curled
    } else {
        FingerState::Unclear
    }
}

/// Thumb is "extended" when it is straight and sticks out away from the palm.
pub fn thumb_extended(lm: &[Pt]) -> bool {
    let [_cmc, mcp, ip, tip] = THUMB.map(|i| lm[i]);
    let straight = cos_between(sub(ip, mcp), sub(tip, ip)) > 0.6;
    let palm = palm_size(lm);
    let index_mcp = lm[5];
    let pinky_mcp = lm[17];
    let away =
        dist(tip, index_mcp) > palm * 0.55 && dist(tip, pinky_mcp) > dist(mcp, pinky_mcp) * 1.05;
    straight && away
}

/// Reference length: wrist → middle MCP.
pub fn palm_size(lm: &[Pt]) -> f32 {
    dist(lm[WRIST], lm[9]).max(1e-3)
}

pub fn classify(lm: &[Pt]) -> Option<Gesture> {
    if lm.len() < 21 {
        return None;
    }
    let palm = palm_size(lm);
    let states = FINGERS.map(|f| finger_state(lm, f));
    let [index, middle, ring, pinky] = states;
    let ext = |s: FingerState| s == FingerState::Extended;
    let curled = |s: FingerState| s == FingerState::Curled;
    let thumb_out = thumb_extended(lm);

    // OK: thumb tip touches index tip, other three fingers up.
    if dist(lm[4], lm[8]) < palm * 0.3 && ext(middle) && ext(ring) && ext(pinky) {
        return Some(Gesture::Ok);
    }

    let four_curled = curled(index) && curled(middle) && curled(ring) && curled(pinky);

    if four_curled && thumb_out {
        let dir = sub(lm[4], lm[2]);
        let vertical = dir[1].abs() > dir[0].abs() * 1.2;
        if vertical {
            // The thumb tip must also be the extreme point of the hand in that direction.
            let ys = lm.iter().map(|p| p[1]);
            if dir[1] < 0.0 && lm[4][1] <= ys.clone().fold(f32::MAX, f32::min) + palm * 0.05 {
                return Some(Gesture::ThumbsUp);
            }
            if dir[1] > 0.0 && lm[4][1] >= ys.fold(f32::MIN, f32::max) - palm * 0.05 {
                return Some(Gesture::ThumbsDown);
            }
        }
    }

    if ext(index) && ext(middle) && curled(ring) && curled(pinky) {
        return Some(Gesture::Peace);
    }

    if ext(index) && ext(middle) && ext(ring) && ext(pinky) && thumb_out {
        return Some(Gesture::OpenPalm);
    }

    if four_curled && !thumb_out {
        return Some(Gesture::Fist);
    }

    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Build a synthetic upright right hand (palm facing camera) with the given
    /// finger states, then rotate by `angle` radians around the wrist and translate.
    pub fn synth_hand(
        index: bool,
        middle: bool,
        ring: bool,
        pinky: bool,
        thumb: ThumbPose,
        angle: f32,
    ) -> Vec<Pt> {
        let mut lm = [[0.0f32, 0.0]; 21];
        lm[0] = [0.0, 0.0];
        // MCP x offsets for index..pinky (right hand seen from front: index on the left).
        let mcp_x = [-30.0, -10.0, 10.0, 28.0];
        let up = [index, middle, ring, pinky];
        for (fi, f) in FINGERS.iter().enumerate() {
            let x = mcp_x[fi];
            let mcp = [x, -90.0];
            lm[f[0]] = mcp;
            if up[fi] {
                lm[f[1]] = [x, -125.0];
                lm[f[2]] = [x, -150.0];
                lm[f[3]] = [x, -172.0];
            } else {
                // Curl: PIP goes up a bit, DIP folds forward/down, TIP back near palm.
                lm[f[1]] = [x, -115.0];
                lm[f[2]] = [x, -95.0];
                lm[f[3]] = [x, -75.0];
            }
        }
        lm[1] = [-25.0, -25.0];
        lm[2] = [-45.0, -45.0];
        match thumb {
            ThumbPose::Side => {
                lm[3] = [-65.0, -60.0];
                lm[4] = [-85.0, -75.0];
            }
            ThumbPose::Tucked => {
                lm[3] = [-35.0, -65.0];
                lm[4] = [-15.0, -70.0];
            }
            ThumbPose::TouchIndex => {
                lm[3] = [-50.0, -110.0];
                lm[4] = [-32.0, -168.0];
                lm[8] = [-30.0, -172.0];
            }
        }
        let (s, c) = angle.sin_cos();
        lm.iter()
            .map(|p| [p[0] * c - p[1] * s + 300.0, p[0] * s + p[1] * c + 300.0])
            .collect()
    }

    #[derive(Clone, Copy)]
    pub enum ThumbPose {
        Side,
        Tucked,
        TouchIndex,
    }

    /// Fist with thumb pointing up: four curled fingers horizontal-ish, thumb up.
    fn thumbs(up: bool) -> Vec<Pt> {
        // Hand turned sideways: knuckles stacked vertically, fingers curled toward camera.
        let mut lm = [[0.0f32, 0.0]; 21];
        lm[0] = [0.0, 0.0];
        for (fi, f) in FINGERS.iter().enumerate() {
            let y = -60.0 + fi as f32 * 18.0;
            lm[f[0]] = [60.0, y];
            lm[f[1]] = [90.0, y];
            lm[f[2]] = [80.0, y + 8.0];
            lm[f[3]] = [62.0, y + 10.0];
        }
        lm[1] = [20.0, -40.0];
        lm[2] = [40.0, -75.0];
        lm[3] = [42.0, -115.0];
        lm[4] = [44.0, -150.0];
        let flip = if up { 1.0 } else { -1.0 };
        lm.iter()
            .map(|p| [p[0] + 300.0, p[1] * flip + 300.0])
            .collect()
    }

    #[test]
    fn open_palm() {
        for a in [0.0, 0.3, -0.3] {
            let lm = synth_hand(true, true, true, true, ThumbPose::Side, a);
            assert_eq!(classify(&lm), Some(Gesture::OpenPalm), "angle {a}");
        }
    }

    #[test]
    fn peace() {
        let lm = synth_hand(true, true, false, false, ThumbPose::Tucked, 0.1);
        assert_eq!(classify(&lm), Some(Gesture::Peace));
    }

    #[test]
    fn fist() {
        let lm = synth_hand(false, false, false, false, ThumbPose::Tucked, 0.0);
        assert_eq!(classify(&lm), Some(Gesture::Fist));
    }

    #[test]
    fn ok_sign() {
        let lm = synth_hand(true, true, true, true, ThumbPose::TouchIndex, 0.0);
        assert_eq!(classify(&lm), Some(Gesture::Ok));
    }

    #[test]
    fn thumbs_up_and_down() {
        assert_eq!(classify(&thumbs(true)), Some(Gesture::ThumbsUp));
        assert_eq!(classify(&thumbs(false)), Some(Gesture::ThumbsDown));
    }

    #[test]
    fn index_only_is_not_a_gesture() {
        let lm = synth_hand(true, false, false, false, ThumbPose::Tucked, 0.0);
        assert_eq!(classify(&lm), None);
    }

    #[test]
    fn too_few_points() {
        assert_eq!(classify(&[[0.0, 0.0]; 5]), None);
    }

    #[test]
    fn finger_states() {
        let lm = synth_hand(true, false, true, false, ThumbPose::Side, 0.0);
        assert_eq!(finger_state(&lm, FINGERS[0]), FingerState::Extended);
        assert_eq!(finger_state(&lm, FINGERS[1]), FingerState::Curled);
        assert!(thumb_extended(&lm));
        let lm = synth_hand(true, true, true, true, ThumbPose::Tucked, 0.0);
        assert!(!thumb_extended(&lm));
    }
}
