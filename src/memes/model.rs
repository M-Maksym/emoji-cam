//! Serializable meme library data model (`library.json`).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::Corner;
use crate::detect::{Emotion, Gesture};

pub const LIBRARY_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemeKind {
    #[default]
    Image,
    Animation,
    Video,
}

impl MemeKind {
    pub fn icon(self) -> &'static str {
        match self {
            MemeKind::Image => "📷",
            MemeKind::Animation => "GIF",
            MemeKind::Video => "🎬",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    Emotion {
        emotion: Emotion,
        min_confidence: f32,
    },
    Gesture {
        gesture: Gesture,
    },
    Combo {
        emotion: Emotion,
        min_confidence: f32,
        gesture: Gesture,
    },
    NoFace,
}

impl Trigger {
    /// Higher = more specific; used to rank candidates (Combo > Gesture > Emotion > NoFace).
    pub fn rank(&self) -> u8 {
        match self {
            Trigger::Combo { .. } => 4,
            Trigger::Gesture { .. } => 3,
            Trigger::Emotion { .. } => 2,
            Trigger::NoFace => 1,
        }
    }

    pub fn icon(&self) -> String {
        match self {
            Trigger::Emotion { emotion, .. } => emotion.icon().to_string(),
            Trigger::Gesture { gesture } => gesture.icon().to_string(),
            Trigger::Combo {
                emotion, gesture, ..
            } => format!("{}+{}", emotion.icon(), gesture.icon()),
            Trigger::NoFace => "🚪".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Playback {
    #[default]
    WhileActive,
    Once,
    FixedDuration {
        ms: u64,
    },
    Loop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChromaKey {
    pub color: [u8; 3],
    /// 0..1, colour distance under which pixels become fully transparent.
    pub tolerance: f32,
    /// 0..1, width of the soft edge above `tolerance`.
    pub softness: f32,
}

impl Default for ChromaKey {
    fn default() -> Self {
        Self {
            color: [0, 255, 0],
            tolerance: 0.25,
            softness: 0.1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoOptions {
    pub trim_start_ms: u64,
    /// 0 = until the end (capped by `max_clip_seconds`).
    pub trim_end_ms: u64,
    pub speed: f32,
    pub chroma_key: Option<ChromaKey>,
}

impl Default for VideoOptions {
    fn default() -> Self {
        Self {
            trim_start_ms: 0,
            trim_end_ms: 0,
            speed: 1.0,
            chroma_key: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayOverride {
    pub corner: Corner,
    pub size_pct: f32,
    pub margin_pct: f32,
}

impl Default for OverlayOverride {
    fn default() -> Self {
        Self {
            corner: Corner::BottomRight,
            size_pct: 28.0,
            margin_pct: 3.0,
        }
    }
}

/// Facts about the media file, filled in during import.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MediaInfo {
    pub width: u32,
    pub height: u32,
    pub has_alpha: bool,
    /// Duration of the cached clip (after trim), ms; 0 for still images.
    pub clip_duration_ms: u64,
    /// Duration of the original source (videos/animations), ms.
    pub source_duration_ms: u64,
    pub frame_count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meme {
    pub id: Uuid,
    pub name: String,
    /// File name inside `memes/files/`.
    pub file: String,
    pub kind: MemeKind,
    pub enabled: bool,
    /// Empty = manual selection only.
    pub triggers: Vec<Trigger>,
    pub priority: i32,
    pub weight: u32,
    pub cooldown_ms: u64,
    pub playback: Playback,
    pub hotkey: Option<String>,
    pub overlay: Option<OverlayOverride>,
    pub video: Option<VideoOptions>,
    /// blake3 of the original file, used to skip duplicates on library import.
    pub file_hash: String,
    pub media: MediaInfo,
    /// Part of the bundled starter set.
    pub builtin: bool,
}

impl Default for Meme {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::new(),
            file: String::new(),
            kind: MemeKind::Image,
            enabled: true,
            triggers: Vec::new(),
            priority: 0,
            weight: 1,
            cooldown_ms: 0,
            playback: Playback::WhileActive,
            hotkey: None,
            overlay: None,
            video: None,
            file_hash: String::new(),
            media: MediaInfo::default(),
            builtin: false,
        }
    }
}

impl Meme {
    pub fn speed(&self) -> f32 {
        self.video
            .as_ref()
            .map(|v| v.speed)
            .unwrap_or(1.0)
            .clamp(0.25, 4.0)
    }

    /// Real-time duration of one playthrough, or None for stills.
    pub fn play_duration_ms(&self) -> Option<u64> {
        if self.media.clip_duration_ms == 0 || self.media.frame_count <= 1 {
            None
        } else {
            Some((self.media.clip_duration_ms as f64 / self.speed() as f64) as u64)
        }
    }

    pub fn is_manual_only(&self) -> bool {
        self.triggers.is_empty()
    }
}

/// Root of `library.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibraryFile {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub memes: Vec<Meme>,
}

impl Default for LibraryFile {
    fn default() -> Self {
        Self {
            version: LIBRARY_VERSION,
            memes: Vec::new(),
        }
    }
}

impl LibraryFile {
    /// Parse and migrate older versions to the current one.
    pub fn from_json(text: &str) -> anyhow::Result<LibraryFile> {
        let mut raw: serde_json::Value = serde_json::from_str(text)?;
        let version = raw.get("version").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if version > LIBRARY_VERSION {
            anyhow::bail!(
                "library.json version {version} is newer than supported ({LIBRARY_VERSION})"
            );
        }
        if version == 0 {
            migrate_v0_to_v1(&mut raw);
        }
        let mut lib: LibraryFile = serde_json::from_value(raw)?;
        lib.version = LIBRARY_VERSION;
        for m in &mut lib.memes {
            m.weight = m.weight.max(1);
        }
        Ok(lib)
    }

    pub fn to_json(&self) -> anyhow::Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}

/// v0 (pre-release prototype) stored a bare array of memes and named the
/// emotion trigger field `threshold`.
fn migrate_v0_to_v1(raw: &mut serde_json::Value) {
    if raw.is_array() {
        let memes = raw.take();
        *raw = serde_json::json!({ "version": 1, "memes": memes });
    }
    if let Some(memes) = raw.get_mut("memes").and_then(|m| m.as_array_mut()) {
        for m in memes {
            if let Some(triggers) = m.get_mut("triggers").and_then(|t| t.as_array_mut()) {
                for t in triggers {
                    if let Some(obj) = t.as_object_mut() {
                        if let Some(th) = obj.remove("threshold") {
                            obj.insert("min_confidence".into(), th);
                        }
                    }
                }
            }
        }
    }
    raw["version"] = serde_json::json!(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Meme {
        Meme {
            name: "Test".into(),
            file: "x.png".into(),
            triggers: vec![
                Trigger::Emotion {
                    emotion: Emotion::Happy,
                    min_confidence: 0.6,
                },
                Trigger::Gesture {
                    gesture: Gesture::ThumbsUp,
                },
                Trigger::Combo {
                    emotion: Emotion::Sad,
                    min_confidence: 0.5,
                    gesture: Gesture::Fist,
                },
                Trigger::NoFace,
            ],
            playback: Playback::FixedDuration { ms: 2500 },
            hotkey: Some("Ctrl+1".into()),
            video: Some(VideoOptions {
                chroma_key: Some(ChromaKey::default()),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn roundtrip_json() {
        let lib = LibraryFile {
            version: LIBRARY_VERSION,
            memes: vec![sample()],
        };
        let text = lib.to_json().unwrap();
        let back = LibraryFile::from_json(&text).unwrap();
        assert_eq!(lib, back);
        assert!(text.contains("\"type\": \"combo\""));
        assert!(text.contains("\"thumbs_up\""));
    }

    #[test]
    fn missing_fields_get_defaults() {
        let id = Uuid::new_v4();
        let text =
            format!(r#"{{"version":1,"memes":[{{"id":"{id}","name":"a","file":"a.png"}}]}}"#);
        let lib = LibraryFile::from_json(&text).unwrap();
        let m = &lib.memes[0];
        assert_eq!(m.id, id);
        assert!(m.enabled);
        assert_eq!(m.weight, 1);
        assert_eq!(m.playback, Playback::WhileActive);
    }

    #[test]
    fn migrates_v0_bare_array() {
        let id = Uuid::new_v4();
        let text = format!(
            r#"[{{"id":"{id}","name":"old","file":"o.gif","triggers":[{{"type":"emotion","emotion":"happy","threshold":0.7}}],"weight":0}}]"#
        );
        let lib = LibraryFile::from_json(&text).unwrap();
        assert_eq!(lib.version, LIBRARY_VERSION);
        assert_eq!(lib.memes.len(), 1);
        assert_eq!(
            lib.memes[0].triggers[0],
            Trigger::Emotion {
                emotion: Emotion::Happy,
                min_confidence: 0.7
            }
        );
        assert_eq!(lib.memes[0].weight, 1);
    }

    #[test]
    fn rejects_future_version() {
        assert!(LibraryFile::from_json(r#"{"version":99,"memes":[]}"#).is_err());
    }

    #[test]
    fn trigger_ranks() {
        assert!(
            Trigger::Combo {
                emotion: Emotion::Happy,
                min_confidence: 0.5,
                gesture: Gesture::Ok
            }
            .rank()
                > Trigger::Gesture {
                    gesture: Gesture::Ok
                }
                .rank()
        );
        assert!(
            Trigger::Gesture {
                gesture: Gesture::Ok
            }
            .rank()
                > Trigger::Emotion {
                    emotion: Emotion::Happy,
                    min_confidence: 0.5
                }
                .rank()
        );
        assert!(
            Trigger::Emotion {
                emotion: Emotion::Happy,
                min_confidence: 0.5
            }
            .rank()
                > Trigger::NoFace.rank()
        );
    }

    #[test]
    fn play_duration_accounts_for_speed() {
        let mut m = sample();
        m.media.clip_duration_ms = 2000;
        m.media.frame_count = 20;
        m.video.as_mut().unwrap().speed = 2.0;
        assert_eq!(m.play_duration_ms(), Some(1000));
        m.media.frame_count = 1;
        assert_eq!(m.play_duration_ms(), None);
    }
}
