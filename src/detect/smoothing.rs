//! Temporal filtering of detector outputs: moving average + hysteresis for
//! emotions, hold-time debouncing for gestures, hold time for "no face".
//!
//! All functions take explicit millisecond timestamps so they are testable.

use std::collections::VecDeque;

use super::{Emotion, FacePresence, Gesture};

/// Moving average of emotion probabilities with hysteresis.
#[derive(Debug, Clone)]
pub struct EmotionSmoother {
    window: usize,
    min_confidence: f32,
    switch_margin: f32,
    history: VecDeque<[f32; 5]>,
    current: Option<Emotion>,
}

impl EmotionSmoother {
    pub fn new(window: usize, min_confidence: f32, switch_margin: f32) -> Self {
        Self {
            window: window.max(1),
            min_confidence,
            switch_margin,
            history: VecDeque::new(),
            current: None,
        }
    }

    pub fn set_params(&mut self, window: usize, min_confidence: f32, switch_margin: f32) {
        self.window = window.max(1);
        self.min_confidence = min_confidence;
        self.switch_margin = switch_margin;
        while self.history.len() > self.window {
            self.history.pop_front();
        }
    }

    pub fn reset(&mut self) {
        self.history.clear();
        self.current = None;
    }

    pub fn current(&self) -> Option<Emotion> {
        self.current
    }

    pub fn average(&self) -> [f32; 5] {
        let mut avg = [0.0f32; 5];
        if self.history.is_empty() {
            return avg;
        }
        for h in &self.history {
            for (a, v) in avg.iter_mut().zip(h) {
                *a += v;
            }
        }
        let n = self.history.len() as f32;
        avg.iter_mut().for_each(|a| *a /= n);
        avg
    }

    /// Feed one inference result; returns the current (emotion, averaged probability).
    pub fn push(&mut self, probs: [f32; 5]) -> Option<(Emotion, f32)> {
        self.history.push_back(probs);
        while self.history.len() > self.window {
            self.history.pop_front();
        }
        let avg = self.average();
        let (best_i, best_p) =
            avg.iter().enumerate().fold(
                (0, f32::MIN),
                |acc, (i, &p)| if p > acc.1 { (i, p) } else { acc },
            );
        let best = Emotion::from_index(best_i).unwrap_or(Emotion::Neutral);
        match self.current {
            None => {
                if best_p > self.min_confidence {
                    self.current = Some(best);
                }
            }
            Some(cur) => {
                let cur_p = avg[cur.index()];
                if best != cur
                    && best_p > self.min_confidence
                    && best_p > cur_p + self.switch_margin
                {
                    self.current = Some(best);
                } else if cur_p < self.min_confidence - self.switch_margin {
                    // Current emotion faded; switch to a confident one or to nothing.
                    self.current = if best_p > self.min_confidence {
                        Some(best)
                    } else {
                        None
                    };
                }
            }
        }
        self.current.map(|e| (e, avg[e.index()]))
    }
}

/// A gesture must be seen continuously for `hold_ms` before it activates;
/// short dropouts (< `release_ms`) do not deactivate it.
#[derive(Debug, Clone)]
pub struct GestureDebouncer {
    hold_ms: u64,
    release_ms: u64,
    candidate: Option<(Gesture, u64)>,
    active: Option<Gesture>,
    last_seen_active_ms: u64,
}

impl GestureDebouncer {
    pub fn new(hold_ms: u64) -> Self {
        Self {
            hold_ms,
            release_ms: 300,
            candidate: None,
            active: None,
            last_seen_active_ms: 0,
        }
    }

    pub fn set_hold_ms(&mut self, hold_ms: u64) {
        self.hold_ms = hold_ms;
    }

    pub fn reset(&mut self) {
        self.candidate = None;
        self.active = None;
    }

    pub fn active(&self) -> Option<Gesture> {
        self.active
    }

    pub fn push(&mut self, raw: Option<Gesture>, now_ms: u64) -> Option<Gesture> {
        match raw {
            Some(g) => {
                match self.candidate {
                    Some((c, _)) if c == g => {}
                    _ => self.candidate = Some((g, now_ms)),
                }
                if self.active == Some(g) {
                    self.last_seen_active_ms = now_ms;
                }
                if let Some((c, since)) = self.candidate {
                    if now_ms.saturating_sub(since) >= self.hold_ms && self.active != Some(c) {
                        self.active = Some(c);
                        self.last_seen_active_ms = now_ms;
                    }
                }
            }
            None => {
                self.candidate = None;
            }
        }
        if let Some(a) = self.active {
            let still = self.candidate.map(|(c, _)| c == a).unwrap_or(false);
            if !still && now_ms.saturating_sub(self.last_seen_active_ms) >= self.release_ms {
                self.active = None;
            }
        }
        self.active
    }
}

/// Tracks whether a face has been absent long enough to count as "person left".
#[derive(Debug, Clone)]
pub struct PresenceTracker {
    hold_ms: u64,
    last_face_ms: Option<u64>,
    first_seen_ms: Option<u64>,
}

impl PresenceTracker {
    pub fn new(hold_ms: u64) -> Self {
        Self {
            hold_ms,
            last_face_ms: None,
            first_seen_ms: None,
        }
    }

    pub fn set_hold_ms(&mut self, hold_ms: u64) {
        self.hold_ms = hold_ms;
    }

    pub fn push(&mut self, face: bool, now_ms: u64) -> FacePresence {
        if self.first_seen_ms.is_none() {
            self.first_seen_ms = Some(now_ms);
        }
        if face {
            self.last_face_ms = Some(now_ms);
            return FacePresence::Present;
        }
        let since = self.last_face_ms.or(self.first_seen_ms).unwrap_or(now_ms);
        if now_ms.saturating_sub(since) >= self.hold_ms {
            FacePresence::Absent
        } else {
            FacePresence::Present
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(h: f32, s: f32, a: f32, su: f32, n: f32) -> [f32; 5] {
        [h, s, a, su, n]
    }

    #[test]
    fn needs_min_confidence_to_start() {
        let mut sm = EmotionSmoother::new(3, 0.5, 0.15);
        assert_eq!(sm.push(p(0.4, 0.1, 0.1, 0.1, 0.3)), None);
        assert_eq!(sm.push(p(0.45, 0.1, 0.1, 0.1, 0.25)), None);
        let r = sm.push(p(0.9, 0.0, 0.0, 0.0, 0.1));
        // avg happy = (0.4+0.45+0.9)/3 = 0.583
        assert_eq!(r.map(|x| x.0), Some(Emotion::Happy));
    }

    #[test]
    fn single_outlier_does_not_switch() {
        let mut sm = EmotionSmoother::new(5, 0.5, 0.15);
        for _ in 0..5 {
            sm.push(p(0.9, 0.0, 0.0, 0.0, 0.1));
        }
        // One surprised frame: avg surprised = 0.18, happy = 0.72 → stays happy.
        let r = sm.push(p(0.0, 0.0, 0.0, 0.9, 0.1));
        assert_eq!(r.map(|x| x.0), Some(Emotion::Happy));
    }

    #[test]
    fn switches_after_sustained_change_with_margin() {
        let mut sm = EmotionSmoother::new(5, 0.5, 0.15);
        for _ in 0..5 {
            sm.push(p(0.9, 0.0, 0.0, 0.0, 0.1));
        }
        let mut switched_at = None;
        for i in 0..6 {
            if let Some((Emotion::Sad, _)) = sm.push(p(0.0, 0.9, 0.0, 0.0, 0.1)) {
                switched_at.get_or_insert(i);
            }
        }
        // After k sad frames: sad = 0.18k, happy = 0.18(5-k). Need sad > 0.5 and > happy + 0.15 → k = 3.
        assert_eq!(switched_at, Some(2));
    }

    #[test]
    fn hysteresis_prevents_flicker_between_close_emotions() {
        let mut sm = EmotionSmoother::new(3, 0.3, 0.15);
        for _ in 0..3 {
            sm.push(p(0.55, 0.45, 0.0, 0.0, 0.0));
        }
        assert_eq!(sm.current(), Some(Emotion::Happy));
        // Sad slightly overtakes: within margin, keep happy.
        for _ in 0..10 {
            sm.push(p(0.45, 0.55, 0.0, 0.0, 0.0));
        }
        assert_eq!(sm.current(), Some(Emotion::Happy));
    }

    #[test]
    fn drops_to_none_when_nothing_confident() {
        let mut sm = EmotionSmoother::new(2, 0.5, 0.15);
        sm.push(p(0.9, 0.0, 0.0, 0.0, 0.1));
        sm.push(p(0.9, 0.0, 0.0, 0.0, 0.1));
        for _ in 0..3 {
            sm.push(p(0.2, 0.2, 0.2, 0.2, 0.2));
        }
        assert_eq!(sm.current(), None);
    }

    #[test]
    fn gesture_requires_hold_time() {
        let mut d = GestureDebouncer::new(400);
        assert_eq!(d.push(Some(Gesture::ThumbsUp), 0), None);
        assert_eq!(d.push(Some(Gesture::ThumbsUp), 200), None);
        assert_eq!(d.push(Some(Gesture::ThumbsUp), 399), None);
        assert_eq!(
            d.push(Some(Gesture::ThumbsUp), 400),
            Some(Gesture::ThumbsUp)
        );
    }

    #[test]
    fn gesture_change_restarts_hold() {
        let mut d = GestureDebouncer::new(400);
        d.push(Some(Gesture::Peace), 0);
        d.push(Some(Gesture::Peace), 300);
        assert_eq!(d.push(Some(Gesture::Fist), 350), None);
        assert_eq!(d.push(Some(Gesture::Fist), 700), None);
        assert_eq!(d.push(Some(Gesture::Fist), 750), Some(Gesture::Fist));
    }

    #[test]
    fn gesture_survives_short_dropout_then_releases() {
        let mut d = GestureDebouncer::new(100);
        d.push(Some(Gesture::OpenPalm), 0);
        assert_eq!(
            d.push(Some(Gesture::OpenPalm), 100),
            Some(Gesture::OpenPalm)
        );
        assert_eq!(d.push(None, 200), Some(Gesture::OpenPalm));
        assert_eq!(d.push(None, 500), None);
    }

    #[test]
    fn presence_needs_hold() {
        let mut t = PresenceTracker::new(1000);
        assert_eq!(t.push(true, 0), FacePresence::Present);
        assert_eq!(t.push(false, 500), FacePresence::Present);
        assert_eq!(t.push(false, 1000), FacePresence::Absent);
        assert_eq!(t.push(true, 1100), FacePresence::Present);
    }
}
