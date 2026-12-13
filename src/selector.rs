//! Decides which meme is on screen. Pure logic, no I/O: the caller feeds the
//! current time, detection snapshot and library, and receives a [`Selection`].
//!
//! Priority: test (3 s preview) > manual > gesture/emotion triggers > nothing.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::detect::{DetectionState, Emotion, FacePresence};
use crate::memes::model::{Meme, Playback, Trigger};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ManualChoice {
    #[default]
    Auto,
    Meme(Uuid),
    NoMeme,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionSource {
    Test,
    Manual,
    Auto,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub meme: Option<Uuid>,
    /// Incremented every time a (re)start of playback is required.
    pub generation: u64,
    pub looping: bool,
    pub source: Option<SelectionSource>,
}

pub struct SelectorInput<'a> {
    pub now_ms: u64,
    pub detection: &'a DetectionState,
    pub memes: &'a [Meme],
    /// Memes whose files are missing/broken.
    pub unavailable: &'a HashSet<Uuid>,
    pub min_display_ms: u64,
    pub show_on_neutral: bool,
    /// Primary memes: preferred over other equally ranked candidates.
    pub preferred: &'a HashSet<Uuid>,
}

#[derive(Clone, Debug)]
struct Current {
    id: Uuid,
    started_ms: u64,
    source: SelectionSource,
}

/// Small deterministic PRNG (xorshift64*), seedable for tests.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next_u64() % n
        }
    }
}

pub struct Selector {
    manual: ManualChoice,
    test: Option<(Uuid, u64)>,
    current: Option<Current>,
    last_id: Option<Uuid>,
    last_started: HashMap<Uuid, u64>,
    /// Once/FixedDuration memes that finished while their trigger is still active.
    spent: HashSet<Uuid>,
    rng: Rng,
    generation: u64,
}

pub const TEST_DURATION_MS: u64 = 3000;

impl Selector {
    pub fn new(seed: u64) -> Self {
        Self {
            manual: ManualChoice::Auto,
            test: None,
            current: None,
            last_id: None,
            last_started: HashMap::new(),
            spent: HashSet::new(),
            rng: Rng::new(seed),
            generation: 0,
        }
    }

    pub fn manual(&self) -> ManualChoice {
        self.manual
    }

    /// Manual choices take effect immediately (no min display time).
    pub fn set_manual(&mut self, choice: ManualChoice) {
        if self.manual != choice {
            self.manual = choice;
            self.test = None;
            if choice == ManualChoice::Auto {
                self.current = None;
            }
        }
    }

    /// Force a meme for [`TEST_DURATION_MS`], then return to the previous mode.
    pub fn test(&mut self, id: Uuid, now_ms: u64) {
        self.test = Some((id, now_ms + TEST_DURATION_MS));
    }

    pub fn current_id(&self) -> Option<Uuid> {
        self.current.as_ref().map(|c| c.id)
    }

    fn output(&self, looping: bool) -> Selection {
        Selection {
            meme: self.current.as_ref().map(|c| c.id),
            generation: self.generation,
            looping,
            source: self.current.as_ref().map(|c| c.source),
        }
    }

    fn start(&mut self, id: Uuid, now_ms: u64, source: SelectionSource) {
        if let Some(c) = &self.current {
            if c.id == id && c.source == source {
                return;
            }
            self.last_id = Some(c.id);
        }
        self.current = Some(Current {
            id,
            started_ms: now_ms,
            source,
        });
        self.generation += 1;
        if source == SelectionSource::Auto {
            self.last_started.insert(id, now_ms);
        }
    }

    fn stop(&mut self) {
        if let Some(c) = self.current.take() {
            self.last_id = Some(c.id);
            self.generation += 1;
        }
    }

    pub fn tick(&mut self, input: &SelectorInput) -> Selection {
        let now = input.now_ms;
        let usable =
            |id: Uuid| input.memes.iter().any(|m| m.id == id) && !input.unavailable.contains(&id);

        // 1. Test preview.
        if let Some((id, until)) = self.test {
            if now < until && usable(id) {
                self.start(id, now, SelectionSource::Test);
                return self.output(true);
            }
            self.test = None;
            if self.current.as_ref().map(|c| c.source) == Some(SelectionSource::Test) {
                self.stop();
            }
        }

        // 2. Manual.
        match self.manual {
            ManualChoice::Meme(id) => {
                if usable(id) {
                    self.start(id, now, SelectionSource::Manual);
                } else {
                    self.stop();
                }
                return self.output(true);
            }
            ManualChoice::NoMeme => {
                self.stop();
                return self.output(false);
            }
            ManualChoice::Auto => {}
        }
        if self
            .current
            .as_ref()
            .map(|c| c.source != SelectionSource::Auto)
            .unwrap_or(false)
        {
            self.stop();
        }

        // 3. Automatic.
        let matching: Vec<(&Meme, u8)> = input
            .memes
            .iter()
            .filter(|m| m.enabled && !input.unavailable.contains(&m.id))
            .filter_map(|m| best_matching_rank(m, input).map(|r| (m, r)))
            .collect();

        // Memes that no longer match are no longer "spent".
        self.spent
            .retain(|id| matching.iter().any(|(m, _)| m.id == *id));

        let eligible: Vec<(&Meme, u8)> = matching
            .iter()
            .copied()
            .filter(|(m, _)| !self.spent.contains(&m.id))
            .filter(|(m, _)| {
                let is_current = self.current.as_ref().map(|c| c.id == m.id).unwrap_or(false);
                is_current
                    || m.cooldown_ms == 0
                    || self
                        .last_started
                        .get(&m.id)
                        .map(|&t| now.saturating_sub(t) >= m.cooldown_ms)
                        .unwrap_or(true)
            })
            .collect();

        let best_rank = eligible.iter().map(|(_, r)| *r).max();
        let best: Vec<&Meme> = match best_rank {
            Some(r) => {
                let same_rank: Vec<&Meme> = eligible
                    .iter()
                    .filter(|(_, rr)| *rr == r)
                    .map(|(m, _)| *m)
                    .collect();
                let top_prio = same_rank.iter().map(|m| m.priority).max().unwrap_or(0);
                same_rank
                    .into_iter()
                    .filter(|m| m.priority == top_prio)
                    .collect()
            }
            None => Vec::new(),
        };
        // A primary meme (chosen per emotion/gesture in the UI) wins among equals.
        let best: Vec<&Meme> = if best.iter().any(|m| input.preferred.contains(&m.id)) {
            best.into_iter()
                .filter(|m| input.preferred.contains(&m.id))
                .collect()
        } else {
            best
        };

        if let Some(cur) = self.current.clone() {
            match input.memes.iter().find(|m| m.id == cur.id) {
                Some(meme) if meme.enabled && !input.unavailable.contains(&meme.id) => {
                    let elapsed = now.saturating_sub(cur.started_ms);
                    let (locked, ended) = playback_state(meme, elapsed, input.min_display_ms);
                    if locked {
                        return self.output(looping_for(&meme.playback));
                    }
                    if ended {
                        if matching.iter().any(|(m, _)| m.id == meme.id) {
                            self.spent.insert(meme.id);
                        }
                        self.stop();
                    } else if best.iter().any(|m| m.id == cur.id) {
                        return self.output(looping_for(&meme.playback));
                    } else {
                        self.stop();
                    }
                }
                _ => self.stop(),
            }
        }

        let best: Vec<&Meme> = best
            .into_iter()
            .filter(|m| !self.spent.contains(&m.id))
            .collect();
        if let Some(chosen) = self.pick_weighted(&best) {
            let looping = looping_for(&chosen.playback);
            let id = chosen.id;
            self.start(id, now, SelectionSource::Auto);
            return self.output(looping);
        }
        self.output(false)
    }

    fn pick_weighted<'m>(&mut self, cands: &[&'m Meme]) -> Option<&'m Meme> {
        if cands.is_empty() {
            return None;
        }
        let pool: Vec<&Meme> = if cands.len() > 1 {
            cands
                .iter()
                .copied()
                .filter(|m| Some(m.id) != self.last_id)
                .collect()
        } else {
            cands.to_vec()
        };
        let total: u64 = pool.iter().map(|m| m.weight.max(1) as u64).sum();
        let mut r = self.rng.below(total);
        for m in &pool {
            let w = m.weight.max(1) as u64;
            if r < w {
                return Some(m);
            }
            r -= w;
        }
        pool.last().copied()
    }
}

fn looping_for(p: &Playback) -> bool {
    !matches!(p, Playback::Once)
}

/// Returns (locked: may not be interrupted, ended: playback finished by itself).
fn playback_state(meme: &Meme, elapsed: u64, min_display_ms: u64) -> (bool, bool) {
    match meme.playback {
        Playback::WhileActive | Playback::Loop => (elapsed < min_display_ms, false),
        Playback::Once => {
            let dur = meme.play_duration_ms().unwrap_or(min_display_ms).max(1);
            (elapsed < dur.max(min_display_ms.min(dur)), elapsed >= dur)
        }
        Playback::FixedDuration { ms } => (elapsed < ms, elapsed >= ms),
    }
}

fn emotion_ok(det: &DetectionState, e: Emotion, min_conf: f32, show_on_neutral: bool) -> bool {
    if e == Emotion::Neutral && !show_on_neutral {
        return false;
    }
    matches!(det.emotion, Some((cur, c)) if cur == e && c >= min_conf)
}

fn trigger_matches(t: &Trigger, input: &SelectorInput) -> bool {
    let det = input.detection;
    match t {
        Trigger::Emotion {
            emotion,
            min_confidence,
        } => emotion_ok(det, *emotion, *min_confidence, input.show_on_neutral),
        Trigger::Gesture { gesture } => det.gesture == Some(*gesture),
        Trigger::Combo {
            emotion,
            min_confidence,
            gesture,
        } => det.gesture == Some(*gesture) && emotion_ok(det, *emotion, *min_confidence, true),
        Trigger::NoFace => det.presence == FacePresence::Absent,
    }
}

fn best_matching_rank(m: &Meme, input: &SelectorInput) -> Option<u8> {
    m.triggers
        .iter()
        .filter(|t| trigger_matches(t, input))
        .map(|t| t.rank())
        .max()
}

/// Which of a meme's triggers currently match (for the live ✓ indicator in the editor).
pub fn trigger_active(t: &Trigger, det: &DetectionState, show_on_neutral: bool) -> bool {
    let empty = HashSet::new();
    let input = SelectorInput {
        now_ms: 0,
        detection: det,
        memes: &[],
        unavailable: &empty,
        min_display_ms: 0,
        show_on_neutral,
        preferred: &empty,
    };
    trigger_matches(t, &input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::Gesture;

    fn meme(name: &str, triggers: Vec<Trigger>) -> Meme {
        Meme {
            name: name.into(),
            triggers,
            ..Default::default()
        }
    }
    fn emo(e: Emotion) -> Trigger {
        Trigger::Emotion {
            emotion: e,
            min_confidence: 0.5,
        }
    }
    fn det(e: Option<Emotion>, g: Option<Gesture>) -> DetectionState {
        DetectionState {
            emotion: e.map(|e| (e, 0.8)),
            gesture: g,
            presence: FacePresence::Present,
            ..Default::default()
        }
    }

    struct H {
        sel: Selector,
        memes: Vec<Meme>,
        unavailable: HashSet<Uuid>,
        min_display: u64,
        neutral: bool,
        preferred: HashSet<Uuid>,
    }
    impl H {
        fn new(memes: Vec<Meme>) -> Self {
            H {
                sel: Selector::new(42),
                memes,
                unavailable: HashSet::new(),
                min_display: 1500,
                neutral: false,
                preferred: HashSet::new(),
            }
        }
        fn tick(&mut self, now: u64, d: &DetectionState) -> Option<Uuid> {
            let input = SelectorInput {
                now_ms: now,
                detection: d,
                memes: &self.memes,
                unavailable: &self.unavailable,
                min_display_ms: self.min_display,
                show_on_neutral: self.neutral,
                preferred: &self.preferred,
            };
            self.sel.tick(&input).meme
        }
        fn id(&self, i: usize) -> Option<Uuid> {
            Some(self.memes[i].id)
        }
    }

    #[test]
    fn nothing_matches_nothing_shown() {
        let mut h = H::new(vec![meme("happy", vec![emo(Emotion::Happy)])]);
        assert_eq!(h.tick(0, &det(Some(Emotion::Sad), None)), None);
        assert_eq!(h.tick(10, &det(None, None)), None);
    }

    #[test]
    fn emotion_trigger_respects_min_confidence() {
        let mut m = meme(
            "happy",
            vec![Trigger::Emotion {
                emotion: Emotion::Happy,
                min_confidence: 0.9,
            }],
        );
        m.weight = 1;
        let mut h = H::new(vec![m]);
        assert_eq!(h.tick(0, &det(Some(Emotion::Happy), None)), None); // 0.8 < 0.9
        let mut d = det(Some(Emotion::Happy), None);
        d.emotion = Some((Emotion::Happy, 0.95));
        assert_eq!(h.tick(10, &d), h.id(0));
    }

    #[test]
    fn gesture_beats_emotion_and_combo_beats_gesture() {
        let mut h = H::new(vec![
            meme("happy", vec![emo(Emotion::Happy)]),
            meme(
                "thumb",
                vec![Trigger::Gesture {
                    gesture: Gesture::ThumbsUp,
                }],
            ),
            meme(
                "combo",
                vec![Trigger::Combo {
                    emotion: Emotion::Happy,
                    min_confidence: 0.5,
                    gesture: Gesture::Peace,
                }],
            ),
        ]);
        h.min_display = 0;
        assert_eq!(
            h.tick(0, &det(Some(Emotion::Happy), Some(Gesture::ThumbsUp))),
            h.id(1)
        );
        assert_eq!(
            h.tick(10, &det(Some(Emotion::Happy), Some(Gesture::Peace))),
            h.id(2)
        );
        assert_eq!(h.tick(20, &det(Some(Emotion::Happy), None)), h.id(0));
    }

    #[test]
    fn priority_picks_highest() {
        let mut a = meme("a", vec![emo(Emotion::Happy)]);
        let mut b = meme("b", vec![emo(Emotion::Happy)]);
        a.priority = 1;
        b.priority = 5;
        let mut h = H::new(vec![a, b]);
        for t in 0..20 {
            assert_eq!(h.tick(t * 100, &det(Some(Emotion::Happy), None)), h.id(1));
        }
    }

    #[test]
    fn min_display_prevents_flicker() {
        let mut h = H::new(vec![
            meme("happy", vec![emo(Emotion::Happy)]),
            meme("sad", vec![emo(Emotion::Sad)]),
        ]);
        assert_eq!(h.tick(0, &det(Some(Emotion::Happy), None)), h.id(0));
        // Switch to sad at 500 ms: still locked.
        assert_eq!(h.tick(500, &det(Some(Emotion::Sad), None)), h.id(0));
        assert_eq!(h.tick(1499, &det(None, None)), h.id(0));
        assert_eq!(h.tick(1500, &det(Some(Emotion::Sad), None)), h.id(1));
    }

    #[test]
    fn while_active_disappears_after_trigger_ends() {
        let mut h = H::new(vec![meme("happy", vec![emo(Emotion::Happy)])]);
        assert_eq!(h.tick(0, &det(Some(Emotion::Happy), None)), h.id(0));
        assert_eq!(h.tick(2000, &det(Some(Emotion::Happy), None)), h.id(0));
        assert_eq!(h.tick(2100, &det(None, None)), None);
    }

    #[test]
    fn current_is_kept_while_still_best_no_reshuffle() {
        let memes: Vec<Meme> = (0..5)
            .map(|i| meme(&format!("h{i}"), vec![emo(Emotion::Happy)]))
            .collect();
        let mut h = H::new(memes);
        let first = h.tick(0, &det(Some(Emotion::Happy), None));
        for t in 1..50 {
            assert_eq!(h.tick(t * 200, &det(Some(Emotion::Happy), None)), first);
        }
    }

    #[test]
    fn weighted_random_and_no_repeat() {
        let mut a = meme("a", vec![emo(Emotion::Happy)]);
        let b = meme("b", vec![emo(Emotion::Happy)]);
        a.weight = 9;
        let mut h = H::new(vec![a, b]);
        h.min_display = 0;
        let mut seq = Vec::new();
        let mut t = 0;
        for _ in 0..200 {
            let shown = h.tick(t, &det(Some(Emotion::Happy), None));
            seq.push(shown);
            t += 10;
            assert_eq!(h.tick(t, &det(None, None)), None);
            t += 10;
        }
        // Never the same meme twice in a row (alternative always exists).
        for w in seq.windows(2) {
            assert_ne!(w[0], w[1]);
        }
    }

    #[test]
    fn weights_bias_choice_without_last_exclusion() {
        // Three memes; exclusion removes only one, so weight bias must show.
        let mut a = meme("a", vec![emo(Emotion::Happy)]);
        a.weight = 20;
        let b = meme("b", vec![emo(Emotion::Happy)]);
        let c = meme("c", vec![emo(Emotion::Happy)]);
        let mut h = H::new(vec![a, b, c]);
        h.min_display = 0;
        let mut count_a = 0;
        let mut t = 0;
        for _ in 0..300 {
            if h.tick(t, &det(Some(Emotion::Happy), None)) == h.id(0) {
                count_a += 1;
            }
            t += 10;
            h.tick(t, &det(None, None));
            t += 10;
        }
        // a can appear at most every other time; with weight 20 it should be close to 150.
        assert!(count_a > 120, "count_a = {count_a}");
    }

    #[test]
    fn cooldown_blocks_reshow() {
        let mut a = meme("a", vec![emo(Emotion::Happy)]);
        a.cooldown_ms = 10_000;
        let mut h = H::new(vec![a]);
        h.min_display = 0;
        assert_eq!(h.tick(0, &det(Some(Emotion::Happy), None)), h.id(0));
        assert_eq!(h.tick(100, &det(None, None)), None);
        assert_eq!(h.tick(200, &det(Some(Emotion::Happy), None)), None);
        assert_eq!(h.tick(10_000, &det(Some(Emotion::Happy), None)), h.id(0));
    }

    #[test]
    fn cooldown_meme_does_not_block_lower_priority() {
        let mut a = meme("a", vec![emo(Emotion::Happy)]);
        a.cooldown_ms = 10_000;
        a.priority = 10;
        let b = meme("b", vec![emo(Emotion::Happy)]);
        let mut h = H::new(vec![a, b]);
        h.min_display = 0;
        assert_eq!(h.tick(0, &det(Some(Emotion::Happy), None)), h.id(0));
        h.tick(100, &det(None, None));
        assert_eq!(h.tick(200, &det(Some(Emotion::Happy), None)), h.id(1));
    }

    #[test]
    fn once_plays_to_end_then_disappears_until_retrigger() {
        let mut a = meme("a", vec![emo(Emotion::Happy)]);
        a.playback = Playback::Once;
        a.media.clip_duration_ms = 3000;
        a.media.frame_count = 30;
        let mut h = H::new(vec![a, meme("sad", vec![emo(Emotion::Sad)])]);
        assert_eq!(h.tick(0, &det(Some(Emotion::Happy), None)), h.id(0));
        // Trigger changes, but Once must finish.
        assert_eq!(h.tick(2000, &det(Some(Emotion::Sad), None)), h.id(0));
        assert_eq!(h.tick(2999, &det(Some(Emotion::Happy), None)), h.id(0));
        // Finished while still happy → not replayed.
        assert_eq!(h.tick(3000, &det(Some(Emotion::Happy), None)), None);
        assert_eq!(h.tick(5000, &det(Some(Emotion::Happy), None)), None);
        // Trigger released and fired again → plays again.
        assert_eq!(h.tick(5100, &det(None, None)), None);
        assert_eq!(h.tick(5200, &det(Some(Emotion::Happy), None)), h.id(0));
    }

    #[test]
    fn fixed_duration_ignores_trigger() {
        let mut a = meme(
            "a",
            vec![Trigger::Gesture {
                gesture: Gesture::Fist,
            }],
        );
        a.playback = Playback::FixedDuration { ms: 4000 };
        let mut h = H::new(vec![a]);
        assert_eq!(h.tick(0, &det(None, Some(Gesture::Fist))), h.id(0));
        assert_eq!(h.tick(3999, &det(None, None)), h.id(0));
        assert_eq!(h.tick(4000, &det(None, None)), None);
    }

    #[test]
    fn manual_overrides_and_is_immediate() {
        let mut h = H::new(vec![
            meme("happy", vec![emo(Emotion::Happy)]),
            meme("manual", vec![]),
        ]);
        assert_eq!(h.tick(0, &det(Some(Emotion::Happy), None)), h.id(0));
        let id = h.memes[1].id;
        h.sel.set_manual(ManualChoice::Meme(id));
        assert_eq!(h.tick(10, &det(Some(Emotion::Happy), None)), Some(id));
        h.sel.set_manual(ManualChoice::NoMeme);
        assert_eq!(h.tick(20, &det(Some(Emotion::Happy), None)), None);
        h.sel.set_manual(ManualChoice::Auto);
        assert_eq!(h.tick(30, &det(Some(Emotion::Happy), None)), h.id(0));
    }

    #[test]
    fn manual_only_memes_never_auto() {
        let mut h = H::new(vec![meme("manual", vec![])]);
        assert_eq!(
            h.tick(0, &det(Some(Emotion::Happy), Some(Gesture::Ok))),
            None
        );
    }

    #[test]
    fn neutral_requires_global_switch() {
        let mut h = H::new(vec![meme("n", vec![emo(Emotion::Neutral)])]);
        assert_eq!(h.tick(0, &det(Some(Emotion::Neutral), None)), None);
        h.neutral = true;
        assert_eq!(h.tick(10, &det(Some(Emotion::Neutral), None)), h.id(0));
    }

    #[test]
    fn no_face_trigger() {
        let mut h = H::new(vec![meme("gone", vec![Trigger::NoFace])]);
        let mut d = det(None, None);
        assert_eq!(h.tick(0, &d), None);
        d.presence = FacePresence::Absent;
        assert_eq!(h.tick(10, &d), h.id(0));
        d.presence = FacePresence::Unknown;
        assert_eq!(h.tick(5000, &d), None);
    }

    #[test]
    fn disabled_and_broken_are_skipped() {
        let mut a = meme("a", vec![emo(Emotion::Happy)]);
        a.enabled = false;
        let b = meme("b", vec![emo(Emotion::Happy)]);
        let mut h = H::new(vec![a, b]);
        h.unavailable.insert(h.memes[1].id);
        assert_eq!(h.tick(0, &det(Some(Emotion::Happy), None)), None);
    }

    #[test]
    fn test_mode_shows_for_three_seconds() {
        let mut h = H::new(vec![
            meme("a", vec![]),
            meme("happy", vec![emo(Emotion::Happy)]),
        ]);
        let id = h.memes[0].id;
        h.sel.test(id, 0);
        assert_eq!(h.tick(0, &det(Some(Emotion::Happy), None)), Some(id));
        assert_eq!(h.tick(2999, &det(Some(Emotion::Happy), None)), Some(id));
        assert_eq!(h.tick(3000, &det(Some(Emotion::Happy), None)), h.id(1));
    }

    #[test]
    fn generation_increments_on_change_only() {
        let mut sel = Selector::new(1);
        let memes = vec![meme("a", vec![emo(Emotion::Happy)])];
        let none = HashSet::new();
        let d = det(Some(Emotion::Happy), None);
        let mk = |now| SelectorInput {
            now_ms: now,
            detection: &d,
            memes: &memes,
            unavailable: &none,
            min_display_ms: 0,
            show_on_neutral: false,
            preferred: &none,
        };
        let g1 = sel.tick(&mk(0)).generation;
        let g2 = sel.tick(&mk(100)).generation;
        assert_eq!(g1, g2);
    }

    #[test]
    fn preferred_meme_wins_among_equals() {
        let memes: Vec<Meme> = (0..4)
            .map(|i| meme(&format!("h{i}"), vec![emo(Emotion::Happy)]))
            .collect();
        let mut h = H::new(memes);
        h.min_display = 0;
        h.preferred.insert(h.memes[2].id);
        for t in 0..30 {
            assert_eq!(h.tick(t * 20, &det(Some(Emotion::Happy), None)), h.id(2));
            h.tick(t * 20 + 10, &det(None, None));
        }
        // A higher-priority meme still beats a preferred one.
        h.memes[0].priority = 5;
        assert_eq!(h.tick(10_000, &det(Some(Emotion::Happy), None)), h.id(0));
    }
}
