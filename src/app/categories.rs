//! "Targets" from the redesign: every emotion and gesture a meme can be bound to,
//! with its colour hue, hotkey and mapping onto meme triggers.

use crate::detect::{DetectionState, Emotion, Gesture};
use crate::i18n::{emotion_name, gesture_name};
use crate::memes::model::{Meme, Trigger};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Emotion(Emotion),
    Gesture(Gesture),
}

/// Display order; the first eight have number hotkeys 1–8 (as in the design).
pub const ALL: [Category; 14] = [
    Category::Emotion(Emotion::Happy),
    Category::Emotion(Emotion::Sad),
    Category::Emotion(Emotion::Angry),
    Category::Emotion(Emotion::Surprised),
    Category::Emotion(Emotion::Neutral),
    Category::Gesture(Gesture::ThumbsUp),
    Category::Gesture(Gesture::ThumbsDown),
    Category::Gesture(Gesture::OpenPalm),
    Category::Gesture(Gesture::Peace),
    Category::Gesture(Gesture::Fist),
    Category::Gesture(Gesture::Ok),
    Category::Gesture(Gesture::Heart),
    Category::Gesture(Gesture::Scuba),
    Category::Gesture(Gesture::Pray),
];

impl Category {
    pub fn id(self) -> &'static str {
        match self {
            Category::Emotion(Emotion::Happy) => "joy",
            Category::Emotion(Emotion::Sad) => "sad",
            Category::Emotion(Emotion::Angry) => "anger",
            Category::Emotion(Emotion::Surprised) => "surprise",
            Category::Emotion(Emotion::Neutral) => "neutral",
            Category::Gesture(Gesture::ThumbsUp) => "up",
            Category::Gesture(Gesture::ThumbsDown) => "down",
            Category::Gesture(Gesture::OpenPalm) => "palm",
            Category::Gesture(Gesture::Peace) => "peace",
            Category::Gesture(Gesture::Fist) => "fist",
            Category::Gesture(Gesture::Ok) => "ok",
            Category::Gesture(Gesture::Heart) => "heart",
            Category::Gesture(Gesture::Scuba) => "scuba",
            Category::Gesture(Gesture::Pray) => "pray",
        }
    }

    #[cfg(test)]
    pub fn from_id(id: &str) -> Option<Category> {
        ALL.iter().copied().find(|c| c.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Category::Emotion(e) => emotion_name(e),
            Category::Gesture(g) => gesture_name(g),
        }
    }

    pub fn is_emotion(self) -> bool {
        matches!(self, Category::Emotion(_))
    }

    /// OKLCH hue from the handoff; None = neutral grey.
    pub fn hue(self) -> Option<f32> {
        Some(match self {
            Category::Emotion(Emotion::Happy) => 75.0,
            Category::Emotion(Emotion::Sad) => 250.0,
            Category::Emotion(Emotion::Angry) => 25.0,
            Category::Emotion(Emotion::Surprised) => 100.0,
            Category::Emotion(Emotion::Neutral) => return None,
            Category::Gesture(Gesture::ThumbsUp) => 150.0,
            Category::Gesture(Gesture::ThumbsDown) => 320.0,
            Category::Gesture(Gesture::OpenPalm) => 200.0,
            Category::Gesture(Gesture::Peace) => 285.0,
            Category::Gesture(Gesture::Fist) => 50.0,
            Category::Gesture(Gesture::Ok) => 180.0,
            Category::Gesture(Gesture::Heart) => 0.0,
            Category::Gesture(Gesture::Scuba) => 230.0,
            Category::Gesture(Gesture::Pray) => 90.0,
        })
    }

    /// Hotkey digit 1–8, if any.
    pub fn key(self) -> Option<u8> {
        ALL.iter()
            .position(|c| *c == self)
            .filter(|i| *i < 8)
            .map(|i| i as u8 + 1)
    }

    pub fn from_key(n: u8) -> Option<Category> {
        if (1..=8).contains(&n) {
            Some(ALL[n as usize - 1])
        } else {
            None
        }
    }

    pub fn trigger(self) -> Trigger {
        match self {
            Category::Emotion(emotion) => Trigger::Emotion {
                emotion,
                min_confidence: 0.6,
            },
            Category::Gesture(gesture) => Trigger::Gesture { gesture },
        }
    }

    pub fn matches(self, t: &Trigger) -> bool {
        match (self, t) {
            (Category::Emotion(e), Trigger::Emotion { emotion, .. }) => e == *emotion,
            (Category::Gesture(g), Trigger::Gesture { gesture }) => g == *gesture,
            (Category::Gesture(g), Trigger::Combo { gesture, .. }) => g == *gesture,
            _ => false,
        }
    }
}

/// Categories a meme belongs to (by its triggers).
pub fn of_meme(m: &Meme) -> Vec<Category> {
    ALL.iter()
        .copied()
        .filter(|c| m.triggers.iter().any(|t| c.matches(t)))
        .collect()
}

/// Memes with no emotion/gesture category (manual only, "person left").
pub fn is_other(m: &Meme) -> bool {
    of_meme(m).is_empty()
}

/// What the detector currently sees: gesture wins over emotion (same priority as memes).
pub fn detected(det: &DetectionState) -> Option<(Category, f32)> {
    if let Some(g) = det.gesture {
        return Some((Category::Gesture(g), 1.0));
    }
    det.emotion.map(|(e, c)| (Category::Emotion(e), c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_ids() {
        assert_eq!(Category::Emotion(Emotion::Happy).key(), Some(1));
        assert_eq!(Category::Gesture(Gesture::OpenPalm).key(), Some(8));
        assert_eq!(Category::Gesture(Gesture::Heart).key(), None);
        assert_eq!(
            Category::from_key(6),
            Some(Category::Gesture(Gesture::ThumbsUp))
        );
        for c in ALL {
            assert_eq!(Category::from_id(c.id()), Some(c));
        }
    }

    #[test]
    fn meme_membership() {
        let m = Meme {
            triggers: vec![
                Trigger::Emotion {
                    emotion: Emotion::Sad,
                    min_confidence: 0.5,
                },
                Trigger::Combo {
                    emotion: Emotion::Happy,
                    min_confidence: 0.5,
                    gesture: Gesture::Fist,
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            of_meme(&m),
            vec![
                Category::Emotion(Emotion::Sad),
                Category::Gesture(Gesture::Fist)
            ]
        );
        assert!(is_other(&Meme {
            triggers: vec![Trigger::NoFace],
            ..Default::default()
        }));
    }
}
