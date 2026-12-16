//! Rule-based gesture classification from 21 MediaPipe hand landmarks.
//!
//! Landmarks are in image coordinates (x right, y **down**). Index layout:
//! 0 wrist; thumb 1-4; index 5-8; middle 9-12; ring 13-16; pinky 17-20
//! (each finger: MCP, PIP, DIP, TIP; thumb: CMC, MCP, IP, TIP).

use std::collections::VecDeque;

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

    if finger_heart(lm, palm, middle, ring, pinky) {
        return Some(Gesture::Heart);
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

/// One-hand "finger heart": thumb and index tips crossed above the knuckles,
/// middle, ring and pinky folded. Unlike a fist, both the thumb tip and the
/// index tip stick out past the index knuckle; unlike pointing or an "L", the
/// thumb tip rests on the index finger.
fn finger_heart(
    lm: &[Pt],
    palm: f32,
    middle: FingerState,
    ring: FingerState,
    pinky: FingerState,
) -> bool {
    let folded = |s: FingerState| s != FingerState::Extended;
    if !(folded(middle) && folded(ring) && folded(pinky)) {
        return false;
    }
    let wrist = lm[WRIST];
    let knuckle = dist(lm[5], wrist);
    let thumb_raised = dist(lm[4], wrist) > knuckle * 1.1;
    let index_raised = dist(lm[8], wrist) > knuckle * 1.1;
    let on_index = [6, 7, 8]
        .iter()
        .map(|&i| dist(lm[4], lm[i]))
        .fold(f32::MAX, f32::min)
        < palm * 0.4;
    thumb_raised && index_raised && on_index
}

/// Two hands forming a heart: index fingertips touch on top, thumb tips touch
/// below them, wrists further down.
pub fn classify_two(a: &[Pt], b: &[Pt]) -> Option<Gesture> {
    if a.len() < 21 || b.len() < 21 {
        return None;
    }
    let s = (palm_size(a) + palm_size(b)) / 2.0;
    let index_touch = dist(a[8], b[8]) < s * 0.6;
    let thumb_touch = dist(a[4], b[4]) < s * 0.6;
    let index_y = (a[8][1] + b[8][1]) / 2.0;
    let thumb_y = (a[4][1] + b[4][1]) / 2.0;
    let wrists_low = a[0][1] > thumb_y && b[0][1] > thumb_y;
    // The two hands must be side by side (not the same hand seen twice).
    let apart = dist(a[0], b[0]) > s * 0.8;
    if index_touch && thumb_touch && index_y < thumb_y - s * 0.3 && wrists_low && apart {
        Some(Gesture::Heart)
    } else {
        None
    }
}

/// Praying hands: index and middle fingertips of both hands touch, wrists are
/// together (unlike the heart, where they are apart), fingers point up. When
/// the nose is known (`nose`: tip + face width), the fingertips must also be
/// in front of the lower face, around the nose.
pub fn classify_pray(a: &[Pt], b: &[Pt], nose: Option<(Pt, f32)>) -> bool {
    if a.len() < 21 || b.len() < 21 {
        return false;
    }
    let s = (palm_size(a) + palm_size(b)) / 2.0;
    let tips_touch = dist(a[8], b[8]) < s * 0.5 && dist(a[12], b[12]) < s * 0.5;
    let wrists_together = dist(a[0], b[0]) < s * 0.8;
    let up = |h: &[Pt]| h[12][1] < h[0][1] - s * 0.8 && h[8][1] < h[0][1] - s * 0.8;
    if !(tips_touch && wrists_together && up(a) && up(b)) {
        return false;
    }
    match nose {
        None => true,
        Some((n, face_w)) => {
            let tip = [(a[8][0] + b[8][0]) / 2.0, (a[8][1] + b[8][1]) / 2.0];
            (tip[0] - n[0]).abs() < face_w * 0.6
                && tip[1] > n[1] - face_w * 0.6
                && tip[1] < n[1] + face_w * 1.2
        }
    }
}

/// Praying hands among the tracked hands (needs two).
pub fn classify_pray_hands(hands: &[Vec<Pt>], nose: Option<(Pt, f32)>) -> bool {
    if hands.len() >= 2 && classify_pray(&hands[0], &hands[1], nose) {
        return true;
    }
    // Pressed palms are usually tracked as a single hand seen edge-on.
    nose.is_some_and(|n| hands.iter().any(|h| pray_edge_on(h, n)))
}

/// Pressed palms as the hand tracker usually sees them: one hand edge-on, so
/// all landmarks collapse into a narrow vertical strip with the fingertips on
/// top, centred under the nose. Needs the face so a random side-on hand
/// elsewhere in the frame does not count.
pub fn pray_edge_on(h: &[Pt], (nose, face_w): (Pt, f32)) -> bool {
    if h.len() < 21 {
        return false;
    }
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for p in h {
        x0 = x0.min(p[0]);
        x1 = x1.max(p[0]);
        y0 = y0.min(p[1]);
        y1 = y1.max(p[1]);
    }
    let (w, ht) = (x1 - x0, y1 - y0);
    let tall = ht > face_w * 0.5;
    let narrow = w < ht * 0.35;
    let up = h[8][1] < h[0][1] - ht * 0.6 && h[12][1] < h[0][1] - ht * 0.6;
    let tip = [(h[8][0] + h[12][0]) / 2.0, (h[8][1] + h[12][1]) / 2.0];
    let centred = (tip[0] - nose[0]).abs() < face_w * 0.5;
    let level = tip[1] > nose[1] - face_w * 0.6 && tip[1] < nose[1] + face_w * 1.6;
    tall && narrow && up && centred && level
}

/// How long the waving hand's positions are remembered.
const WAVE_WINDOW_MS: u64 = 1500;
/// A detected wave counts for this long after it was last seen, so the
/// gesture does not flicker between swings or when the moving hand blurs.
const WAVE_GRACE_MS: u64 = 600;

/// "Scuba cat": one hand touches the nose while the other hand waves
/// side to side. Needs the nose position from the face detector and a short
/// history of the waving hand, so it is stateful (unlike [`classify`]).
#[derive(Default)]
pub struct ScubaTracker {
    /// (time, hand centre x, palm size) of the hand that is not on the nose.
    samples: VecDeque<(u64, f32, f32)>,
    last_wave_ms: Option<u64>,
}

impl ScubaTracker {
    pub fn reset(&mut self) {
        self.samples.clear();
        self.last_wave_ms = None;
    }

    /// `nose`: nose tip and face width in the same pixels as `hands`.
    pub fn update(&mut self, hands: &[Vec<Pt>], nose: Option<(Pt, f32)>, now_ms: u64) -> bool {
        let Some((nose, face_w)) = nose else {
            self.reset();
            return false;
        };
        let hands: Vec<&Vec<Pt>> = hands.iter().filter(|h| h.len() >= 21).collect();
        let touching = hands.iter().position(|h| touches_nose(h, nose, face_w));
        let Some(touching) = touching else {
            self.reset();
            return false;
        };
        if let Some(other) = hands.iter().enumerate().find(|(i, _)| *i != touching) {
            let h = other.1;
            let cx = h.iter().map(|p| p[0]).sum::<f32>() / h.len() as f32;
            self.samples.push_back((now_ms, cx, palm_size(h)));
        }
        while self
            .samples
            .front()
            .is_some_and(|(t, _, _)| now_ms.saturating_sub(*t) > WAVE_WINDOW_MS)
        {
            self.samples.pop_front();
        }
        if is_waving(&self.samples) {
            self.last_wave_ms = Some(now_ms);
        }
        self.last_wave_ms
            .is_some_and(|t| now_ms.saturating_sub(t) <= WAVE_GRACE_MS)
    }
}

/// A fingertip of this hand is on (or right next to) the nose tip.
fn touches_nose(h: &[Pt], nose: Pt, face_w: f32) -> bool {
    let r = (face_w * 0.3).max(palm_size(h) * 0.35);
    [4, 8, 12, 16, 20].iter().any(|&i| dist(h[i], nose) < r)
}

/// Side-to-side motion: the hand travelled at least ~half a palm and turned
/// back at least once (small jitter is ignored).
fn is_waving(samples: &VecDeque<(u64, f32, f32)>) -> bool {
    if samples.len() < 3 {
        return false;
    }
    let palm = samples.iter().map(|s| s.2).sum::<f32>() / samples.len() as f32;
    let (lo, hi) = samples.iter().fold((f32::MAX, f32::MIN), |(lo, hi), s| {
        (lo.min(s.1), hi.max(s.1))
    });
    if hi - lo < palm * 0.5 {
        return false;
    }
    let jitter = palm * 0.15;
    let mut anchor = samples[0].1;
    let mut dir = 0.0f32;
    let mut reversals = 0;
    for s in samples.iter().skip(1) {
        let d = s.1 - anchor;
        if d.abs() < jitter {
            continue;
        }
        let sd = d.signum();
        if dir != 0.0 && sd != dir {
            reversals += 1;
        }
        dir = sd;
        anchor = s.1;
    }
    reversals >= 1
}

/// Gesture for all tracked hands: two-hand gestures win, otherwise the first
/// hand with a recognised gesture.
pub fn classify_hands(hands: &[Vec<Pt>]) -> Option<Gesture> {
    if hands.len() >= 2 {
        if let Some(g) = classify_two(&hands[0], &hands[1]) {
            return Some(g);
        }
    }
    hands.iter().find_map(|h| classify(h))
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

    /// Index bent up, thumb tip crossed over the index DIP, other fingers curled.
    fn finger_heart_hand(angle: f32) -> Vec<Pt> {
        let mut lm = synth_hand(false, false, false, false, ThumbPose::Tucked, 0.0);
        let raw: [(usize, Pt); 5] = [
            (6, [-30.0, -125.0]),
            (7, [-20.0, -140.0]),
            (8, [-8.0, -145.0]),
            (3, [-50.0, -100.0]),
            (4, [-15.0, -140.0]),
        ];
        let (s, c) = angle.sin_cos();
        for (i, p) in raw {
            lm[i] = [p[0] + 300.0, p[1] + 300.0];
        }
        lm.iter()
            .map(|p| {
                let (x, y) = (p[0] - 300.0, p[1] - 300.0);
                [x * c - y * s + 300.0, x * s + y * c + 300.0]
            })
            .collect()
    }

    #[test]
    fn finger_heart_one_hand() {
        for a in [0.0, 0.4, -0.4] {
            assert_eq!(
                classify(&finger_heart_hand(a)),
                Some(Gesture::Heart),
                "angle {a}"
            );
        }
        assert_eq!(
            classify_hands(&[finger_heart_hand(0.0)]),
            Some(Gesture::Heart)
        );
    }

    /// A hand whose index fingertip is at `tip`, shifted to `x`.
    fn hand_at(x: f32, tip: Option<Pt>) -> Vec<Pt> {
        let mut h = synth_hand(true, true, true, true, ThumbPose::Side, 0.0);
        for p in h.iter_mut() {
            p[0] += x - 300.0;
        }
        if let Some(t) = tip {
            let d = sub(t, h[8]);
            for p in h.iter_mut() {
                *p = [p[0] + d[0], p[1] + d[1]];
            }
        }
        h
    }

    #[test]
    fn scuba_needs_nose_touch_and_wave() {
        let nose = ([640.0, 300.0], 200.0);
        let on_nose = hand_at(0.0, Some(nose.0));
        // 8 Hz for 2 s, other hand swinging ±80 px at ~1.5 Hz.
        let wave = |amp: f32| {
            let mut t = ScubaTracker::default();
            let mut hits = 0;
            for i in 0..16u64 {
                let ms = i * 125;
                let x = 1000.0 + amp * (ms as f32 / 1000.0 * 1.5 * std::f32::consts::TAU).sin();
                if t.update(&[on_nose.clone(), hand_at(x, None)], Some(nose), ms) {
                    hits += 1;
                }
            }
            hits
        };
        assert!(wave(80.0) >= 8, "waving with hand on nose");
        assert_eq!(wave(0.0), 0, "still hand is not a wave");

        // Waving without touching the nose.
        let mut t = ScubaTracker::default();
        for i in 0..16u64 {
            let x = if i % 2 == 0 { 900.0 } else { 1100.0 };
            let off = hand_at(200.0, None);
            assert!(!t.update(&[off, hand_at(x, None)], Some(nose), i * 125));
        }
        // No face → never.
        let mut t = ScubaTracker::default();
        for i in 0..16u64 {
            let x = if i % 2 == 0 { 900.0 } else { 1100.0 };
            assert!(!t.update(&[on_nose.clone(), hand_at(x, None)], None, i * 125));
        }
    }

    /// Two hands pressed together, fingers up, tips at x=300, y≈190.
    fn pray_hands() -> (Vec<Pt>, Vec<Pt>) {
        let half = |dir: f32| -> Vec<Pt> {
            let x = |dx: f32| 300.0 + dir * dx;
            let mut lm = vec![[x(18.0), 300.0]; 21];
            lm[0] = [x(15.0), 400.0];
            lm[9] = [x(20.0), 300.0];
            lm[5] = [x(18.0), 305.0];
            lm[8] = [x(3.0), 200.0];
            lm[12] = [x(3.0), 190.0];
            lm[4] = [x(10.0), 290.0];
            lm
        };
        (half(-1.0), half(1.0))
    }

    #[test]
    fn pray() {
        let (a, b) = pray_hands();
        assert!(classify_pray(&a, &b, None));
        // Near the nose → yes; hands far below the face → no.
        assert!(classify_pray(&a, &b, Some(([300.0, 180.0], 200.0))));
        assert!(!classify_pray(&a, &b, Some(([300.0, -200.0], 200.0))));
        assert!(classify_pray_hands(&[a.clone(), b.clone()], None));
        // Praying is not a heart, and a heart is not praying.
        assert_eq!(classify_two(&a, &b), None);
        let (ha, hb) = heart_hands();
        assert!(!classify_pray(&ha, &hb, None));
        // Hands pulled apart → no.
        let far: Vec<Pt> = b.iter().map(|p| [p[0] + 200.0, p[1]]).collect();
        assert!(!classify_pray(&a, &far, None));
    }

    #[test]
    fn pray_single_hand_edge_on() {
        // Landmarks from a real frame: palms pressed, tracked as one thin hand
        // (wrist at the bottom, fingertips up), face 240 px wide, nose at (700, 400).
        let mut h = vec![[0.0f32, 0.0]; 21];
        for (i, p) in h.iter_mut().enumerate() {
            let t = i as f32 / 20.0;
            *p = [750.0 - 45.0 * t, 905.0 - 300.0 * t];
        }
        h[0] = [755.0, 905.0];
        h[8] = [702.0, 600.0];
        h[12] = [700.0, 595.0];
        let nose = ([700.0, 400.0], 240.0);
        assert!(pray_edge_on(&h, nose));
        assert!(classify_pray_hands(std::slice::from_ref(&h), Some(nose)));
        // Without a face we do not guess.
        assert!(!classify_pray_hands(std::slice::from_ref(&h), None));
        // Off to the side of the face → no.
        assert!(!pray_edge_on(&h, ([300.0, 400.0], 240.0)));
        // An open palm facing the camera is wide, not edge-on.
        let open = synth_hand(true, true, true, true, ThumbPose::Side, 0.0);
        assert!(!pray_edge_on(&open, ([300.0, 100.0], 120.0)));
    }

    /// Left and right hand meeting in a heart shape.
    fn heart_hands() -> (Vec<Pt>, Vec<Pt>) {
        let half = |dir: f32| -> Vec<Pt> {
            let mut lm = vec![[0.0f32, 0.0]; 21];
            let x = |dx: f32| 300.0 + dir * dx;
            lm[0] = [x(90.0), 380.0]; // wrist, low and outside
            lm[9] = [x(80.0), 300.0]; // middle MCP
            lm[5] = [x(70.0), 290.0];
            lm[13] = [x(85.0), 305.0];
            lm[17] = [x(90.0), 315.0];
            lm[8] = [x(4.0), 200.0]; // index tip at the top centre
            lm[4] = [x(4.0), 330.0]; // thumb tip at the bottom centre
            for i in [1, 2, 3, 6, 7, 10, 11, 12, 14, 15, 16, 18, 19, 20] {
                lm[i] = [x(60.0), 280.0];
            }
            lm
        };
        (half(-1.0), half(1.0))
    }

    #[test]
    fn heart_with_two_hands() {
        let (a, b) = heart_hands();
        assert_eq!(classify_two(&a, &b), Some(Gesture::Heart));
        assert_eq!(
            classify_hands(&[a.clone(), b.clone()]),
            Some(Gesture::Heart)
        );
        // Same hand twice is not a heart.
        assert_eq!(classify_two(&a, &a), None);
        // Hands apart → no heart.
        let far: Vec<Pt> = b.iter().map(|p| [p[0] + 300.0, p[1]]).collect();
        assert_eq!(classify_two(&a, &far), None);
    }

    #[test]
    fn single_hand_falls_back() {
        let open = synth_hand(true, true, true, true, ThumbPose::Side, 0.0);
        let fist = synth_hand(false, false, false, false, ThumbPose::Tucked, 0.0);
        assert_eq!(
            classify_hands(std::slice::from_ref(&open)),
            Some(Gesture::OpenPalm)
        );
        assert_eq!(classify_hands(&[open, fist]), Some(Gesture::OpenPalm));
        assert_eq!(classify_hands(&[]), None);
    }
}
