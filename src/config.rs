//! Application settings stored in `config.toml`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::BottomRight,
        Corner::BottomLeft,
        Corner::TopRight,
        Corner::TopLeft,
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Empty = first available device.
    pub camera_device: String,
    pub output_width: u32,
    pub output_height: u32,
    pub output_fps: u32,
    pub mirror_output: bool,
    /// UI only: preview fills the window.
    pub big_preview: bool,
    /// Meme hotkeys with modifiers also work when another app has focus.
    pub global_hotkeys: bool,
    pub detection: DetectionConfig,
    pub overlay: OverlayConfig,
    pub library: LibraryConfig,
    pub ui: UiConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            camera_device: String::new(),
            output_width: 1280,
            output_height: 720,
            output_fps: 30,
            mirror_output: false,
            big_preview: false,
            global_hotkeys: true,
            detection: DetectionConfig::default(),
            overlay: OverlayConfig::default(),
            library: LibraryConfig::default(),
            ui: UiConfig::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetectionConfig {
    pub emotions_enabled: bool,
    pub gestures_enabled: bool,
    pub rate_hz: u32,
    /// Width the camera frame is downscaled to before face/palm detection.
    pub analysis_width: u32,
    pub min_confidence: f32,
    pub switch_margin: f32,
    pub smoothing_window: usize,
    pub min_display_ms: u64,
    pub gesture_hold_ms: u64,
    pub no_face_hold_ms: u64,
}

impl Default for DetectionConfig {
    fn default() -> Self {
        Self {
            emotions_enabled: true,
            gestures_enabled: true,
            rate_hz: 8,
            analysis_width: 320,
            min_confidence: 0.7,
            switch_margin: 0.15,
            smoothing_window: 5,
            min_display_ms: 1500,
            gesture_hold_ms: 400,
            no_face_hold_ms: 1000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayConfig {
    pub corner: Corner,
    pub size_pct: f32,
    pub margin_pct: f32,
    pub fade_ms: u64,
    /// Rounded corners + shadow for memes without transparency.
    pub video_frame: bool,
    pub show_on_neutral: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            corner: Corner::BottomRight,
            size_pct: 28.0,
            margin_pct: 3.0,
            fade_ms: 150,
            video_frame: true,
            show_on_neutral: false,
        }
    }
}

/// UI state persisted between runs (redesign).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UiConfig {
    /// "uk" / "en"; None = system language.
    pub lang: Option<String>,
    pub show_emotion_on_video: bool,
    pub show_frames: bool,
    pub settings_tab: bool,
    pub emotions_collapsed: bool,
    pub gestures_collapsed: bool,
    pub other_collapsed: bool,
    pub mini_expanded: bool,
    pub mini_pos: Option<[f32; 2]>,
    /// Primary meme per category id ("joy", "up", …).
    pub primary: std::collections::BTreeMap<String, uuid::Uuid>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryConfig {
    pub max_import_mb: u64,
    pub max_clip_side_px: u32,
    pub max_clip_fps: u32,
    pub max_clip_seconds: u32,
}

impl Default for LibraryConfig {
    fn default() -> Self {
        Self {
            max_import_mb: 200,
            max_clip_side_px: 480,
            max_clip_fps: 15,
            max_clip_seconds: 10,
        }
    }
}

impl Config {
    /// Clamp values to sane ranges (protects against hand-edited configs).
    pub fn sanitize(&mut self) {
        let valid_res = (self.output_width, self.output_height);
        if !matches!(
            valid_res,
            (1280, 720) | (640, 480) | (640, 360) | (1920, 1080)
        ) {
            self.output_width = 1280;
            self.output_height = 720;
        }
        self.output_fps = self.output_fps.clamp(5, 60);
        let d = &mut self.detection;
        d.rate_hz = d.rate_hz.clamp(2, 15);
        d.analysis_width = d.analysis_width.clamp(160, 1280);
        d.min_confidence = d.min_confidence.clamp(0.05, 0.99);
        d.switch_margin = d.switch_margin.clamp(0.0, 0.9);
        d.smoothing_window = d.smoothing_window.clamp(1, 30);
        let o = &mut self.overlay;
        o.size_pct = o.size_pct.clamp(5.0, 80.0);
        o.margin_pct = o.margin_pct.clamp(0.0, 25.0);
        o.fade_ms = o.fade_ms.min(2000);
        let l = &mut self.library;
        l.max_clip_side_px = l.max_clip_side_px.clamp(64, 1280);
        l.max_clip_fps = l.max_clip_fps.clamp(1, 60);
        l.max_clip_seconds = l.max_clip_seconds.clamp(1, 120);
        l.max_import_mb = l.max_import_mb.clamp(1, 4096);
    }

    /// Load the config. Missing file → defaults (and the file is created).
    /// Corrupt file → renamed to `.bak`, defaults are written.
    pub fn load_or_default(path: &Path) -> Config {
        match std::fs::read_to_string(path) {
            Ok(text) => match toml::from_str::<Config>(&text) {
                Ok(mut cfg) => {
                    cfg.sanitize();
                    cfg
                }
                Err(e) => {
                    tracing::warn!(
                        "config {} is corrupt ({e}); backing up and resetting",
                        path.display()
                    );
                    let bak = backup_path(path);
                    let _ = std::fs::rename(path, &bak);
                    let cfg = Config::default();
                    if let Err(e) = cfg.save(path) {
                        tracing::warn!("cannot write default config: {e}");
                    }
                    cfg
                }
            },
            Err(_) => {
                let cfg = Config::default();
                if let Err(e) = cfg.save(path) {
                    tracing::warn!("cannot write default config: {e}");
                }
                cfg
            }
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let text = toml::to_string_pretty(self)?;
        crate::platform::write_atomic(path, text.as_bytes())
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".bak");
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let c = Config::default();
        assert_eq!(
            (c.output_width, c.output_height, c.output_fps),
            (1280, 720, 30)
        );
        assert!(!c.mirror_output);
        assert_eq!(c.detection.rate_hz, 8);
        assert_eq!(c.detection.min_display_ms, 1500);
        assert!(!c.ui.show_emotion_on_video);
        assert_eq!(c.overlay.corner, Corner::BottomRight);
        assert!(!c.overlay.show_on_neutral);
        assert_eq!(c.library.max_import_mb, 200);
    }

    #[test]
    fn partial_file_uses_defaults_for_missing_fields() {
        let c: Config =
            toml::from_str("output_fps = 15\n[overlay]\ncorner = \"top_left\"\nunknown_key = 5\n")
                .unwrap();
        assert_eq!(c.output_fps, 15);
        assert_eq!(c.overlay.corner, Corner::TopLeft);
        assert_eq!(c.overlay.size_pct, 28.0);
        assert_eq!(c.detection, DetectionConfig::default());
    }

    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        c.overlay.corner = Corner::TopRight;
        c.detection.gestures_enabled = false;
        let text = toml::to_string_pretty(&c).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(c, back);
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        std::fs::write(&p, "this is = = not toml [[[").unwrap();
        let c = Config::load_or_default(&p);
        assert_eq!(c, Config::default());
        assert!(dir.path().join("config.toml.bak").exists());
        // New file is valid.
        let again = Config::load_or_default(&p);
        assert_eq!(again, Config::default());
    }

    #[test]
    fn missing_file_creates_default() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join("config.toml");
        let c = Config::load_or_default(&p);
        assert_eq!(c, Config::default());
        assert!(p.exists());
    }

    #[test]
    fn sanitize_clamps() {
        let mut c = Config::default();
        c.detection.rate_hz = 100;
        c.output_width = 123;
        c.overlay.size_pct = 500.0;
        c.sanitize();
        assert_eq!(c.detection.rate_hz, 15);
        assert_eq!(c.output_width, 1280);
        assert_eq!(c.overlay.size_pct, 80.0);
    }
}
