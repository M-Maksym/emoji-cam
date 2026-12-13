//! User-managed meme library: `library.json`, media files, cached clips, thumbnails.

pub mod bundle;
pub mod chroma;
pub mod clip;
pub mod decode;
pub mod import;
pub mod model;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Context;
use uuid::Uuid;

use crate::config::LibraryConfig;
use model::{LibraryFile, Meme};

#[derive(Clone, Debug)]
pub struct LibraryPaths {
    pub root: PathBuf,
    pub files: PathBuf,
    pub cache: PathBuf,
    pub thumbs: PathBuf,
    pub incoming: PathBuf,
}

impl LibraryPaths {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            files: root.join("files"),
            cache: root.join("cache"),
            thumbs: root.join("thumbs"),
            incoming: root.join("incoming"),
        }
    }

    pub fn library_json(&self) -> PathBuf {
        self.root.join("library.json")
    }
    pub fn file(&self, m: &Meme) -> PathBuf {
        self.files.join(&m.file)
    }
    pub fn clip(&self, id: Uuid) -> PathBuf {
        self.cache.join(format!("{id}.clip"))
    }
    pub fn thumb(&self, id: Uuid) -> PathBuf {
        self.thumbs.join(format!("{id}.png"))
    }
    /// First source frame before chroma key (for the colour picker).
    pub fn source_preview(&self, id: Uuid) -> PathBuf {
        self.thumbs.join(format!("{id}_src.png"))
    }
    /// Strip of frames across the whole source video (trim timeline).
    pub fn timeline(&self, id: Uuid) -> PathBuf {
        self.thumbs.join(format!("{id}_timeline.png"))
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        for d in [
            &self.root,
            &self.files,
            &self.cache,
            &self.thumbs,
            &self.incoming,
        ] {
            std::fs::create_dir_all(d)?;
        }
        Ok(())
    }
}

/// Immutable view of the library for the pipeline threads.
#[derive(Clone, Debug, Default)]
pub struct LibrarySnapshot {
    pub memes: Vec<Meme>,
    pub unavailable: HashSet<Uuid>,
    pub cache_dir: PathBuf,
    pub revision: u64,
    /// Primary memes chosen per emotion/gesture: preferred when several match.
    pub preferred: HashSet<Uuid>,
}

impl LibrarySnapshot {
    pub fn get(&self, id: Uuid) -> Option<&Meme> {
        self.memes.iter().find(|m| m.id == id)
    }
    pub fn clip_path(&self, id: Uuid) -> PathBuf {
        self.cache_dir.join(format!("{id}.clip"))
    }
}

/// Hash of everything that influences the cached clip's pixels.
pub fn clip_params_hash(m: &Meme, cfg: &LibraryConfig) -> u64 {
    let mut h = blake3::Hasher::new();
    h.update(&clip::CLIP_VERSION.to_le_bytes());
    h.update(m.file_hash.as_bytes());
    h.update(m.file.as_bytes());
    h.update(&cfg.max_clip_side_px.to_le_bytes());
    h.update(&cfg.max_clip_fps.to_le_bytes());
    h.update(&cfg.max_clip_seconds.to_le_bytes());
    if let Some(v) = &m.video {
        h.update(&v.trim_start_ms.to_le_bytes());
        h.update(&v.trim_end_ms.to_le_bytes());
        if let Some(k) = &v.chroma_key {
            h.update(&k.color);
            h.update(&k.tolerance.to_le_bytes());
            h.update(&k.softness.to_le_bytes());
        }
    }
    let b = h.finalize();
    u64::from_le_bytes(b.as_bytes()[..8].try_into().unwrap_or([0; 8]))
}

pub struct MemeLibrary {
    pub paths: LibraryPaths,
    pub memes: Vec<Meme>,
    /// Meme id → human readable problem (missing file, broken clip...).
    pub broken: HashMap<Uuid, String>,
    /// Memes currently being (re)built in the background.
    pub building: HashSet<Uuid>,
    pub revision: u64,
    /// True when library.json did not exist (first run).
    pub fresh: bool,
}

impl MemeLibrary {
    pub fn open(root: &Path) -> anyhow::Result<MemeLibrary> {
        let paths = LibraryPaths::new(root);
        paths
            .ensure()
            .with_context(|| format!("create {}", root.display()))?;
        cleanup_temp_files(&paths);
        let json_path = paths.library_json();
        let (memes, fresh) = match std::fs::read_to_string(&json_path) {
            Ok(text) => match LibraryFile::from_json(&text) {
                Ok(lib) => (lib.memes, false),
                Err(e) => {
                    tracing::error!("library.json is corrupt ({e}); backing up and starting empty");
                    let _ = std::fs::rename(&json_path, root.join("library.json.bak"));
                    (Vec::new(), false)
                }
            },
            Err(_) => (Vec::new(), true),
        };
        Ok(MemeLibrary {
            paths,
            memes,
            broken: HashMap::new(),
            building: HashSet::new(),
            revision: 1,
            fresh,
        })
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let lib = LibraryFile {
            version: model::LIBRARY_VERSION,
            memes: self.memes.clone(),
        };
        crate::platform::write_atomic(&self.paths.library_json(), lib.to_json()?.as_bytes())
    }

    pub fn touch(&mut self) {
        self.revision += 1;
        if let Err(e) = self.save() {
            tracing::error!("saving library.json failed: {e:#}");
        }
    }

    pub fn get(&self, id: Uuid) -> Option<&Meme> {
        self.memes.iter().find(|m| m.id == id)
    }

    pub fn get_mut(&mut self, id: Uuid) -> Option<&mut Meme> {
        self.memes.iter_mut().find(|m| m.id == id)
    }

    pub fn contains_hash(&self, hash: &str) -> bool {
        !hash.is_empty() && self.memes.iter().any(|m| m.file_hash == hash)
    }

    /// Check files and caches. Returns memes whose clip must be rebuilt.
    pub fn verify(&mut self, cfg: &LibraryConfig) -> Vec<Meme> {
        self.broken.clear();
        let mut rebuild = Vec::new();
        for m in &self.memes {
            let file = self.paths.file(m);
            if !file.is_file() {
                tracing::warn!("meme '{}' file missing: {}", m.name, file.display());
                self.broken.insert(m.id, "Файл мема відсутній".into());
                continue;
            }
            let expected = clip_params_hash(m, cfg);
            match clip::read_header(&self.paths.clip(m.id)) {
                Ok(h) if h.params_hash == expected => {}
                Ok(_) | Err(_) => rebuild.push(m.clone()),
            }
        }
        for m in &rebuild {
            self.building.insert(m.id);
        }
        rebuild
    }

    pub fn snapshot(&self) -> LibrarySnapshot {
        let mut unavailable: HashSet<Uuid> = self.broken.keys().copied().collect();
        unavailable.extend(self.building.iter().copied());
        LibrarySnapshot {
            memes: self.memes.clone(),
            unavailable,
            cache_dir: self.paths.cache.clone(),
            revision: self.revision,
            preferred: HashSet::new(),
        }
    }

    /// Insert or replace a meme record.
    pub fn upsert(&mut self, m: Meme) {
        self.broken.remove(&m.id);
        self.building.remove(&m.id);
        match self.memes.iter_mut().find(|x| x.id == m.id) {
            Some(slot) => *slot = m,
            None => self.memes.push(m),
        }
        self.touch();
    }

    pub fn remove(&mut self, id: Uuid) {
        if let Some(pos) = self.memes.iter().position(|m| m.id == id) {
            let m = self.memes.remove(pos);
            // Keep the media file if another record (duplicate) still uses it.
            if !self.memes.iter().any(|o| o.file == m.file) {
                let _ = std::fs::remove_file(self.paths.file(&m));
            }
            for p in [
                self.paths.clip(id),
                self.paths.thumb(id),
                self.paths.source_preview(id),
                self.paths.timeline(id),
            ] {
                let _ = std::fs::remove_file(p);
            }
            self.broken.remove(&id);
            self.building.remove(&id);
            self.touch();
        }
    }

    /// Copy a meme record; media file is shared, caches are copied.
    pub fn duplicate(&mut self, id: Uuid) -> Option<Uuid> {
        let src = self.get(id)?.clone();
        let mut copy = src.clone();
        copy.id = Uuid::new_v4();
        copy.name = format!("{} (копія)", src.name);
        copy.hotkey = None;
        copy.builtin = false;
        for (a, b) in [
            (self.paths.clip(id), self.paths.clip(copy.id)),
            (self.paths.thumb(id), self.paths.thumb(copy.id)),
            (
                self.paths.source_preview(id),
                self.paths.source_preview(copy.id),
            ),
            (self.paths.timeline(id), self.paths.timeline(copy.id)),
        ] {
            if a.exists() {
                let _ = std::fs::copy(a, b);
            }
        }
        let new_id = copy.id;
        let pos = self
            .memes
            .iter()
            .position(|m| m.id == id)
            .map(|p| p + 1)
            .unwrap_or(self.memes.len());
        self.memes.insert(pos, copy);
        self.touch();
        Some(new_id)
    }

    /// Hotkey already used by another meme?
    pub fn hotkey_conflict(&self, id: Uuid, hotkey: &str) -> Option<&Meme> {
        self.memes.iter().find(|m| {
            m.id != id
                && m.hotkey
                    .as_deref()
                    .map(|h| h.eq_ignore_ascii_case(hotkey))
                    .unwrap_or(false)
        })
    }
}

/// Remove leftovers of interrupted imports (`*.tmp`) and stale incoming files.
pub fn cleanup_temp_files(paths: &LibraryPaths) {
    for dir in [&paths.files, &paths.cache, &paths.thumbs, &paths.root] {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "tmp").unwrap_or(false) {
                    tracing::info!("removing interrupted import leftover {}", p.display());
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&paths.incoming);
    let _ = std::fs::create_dir_all(&paths.incoming);
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{Trigger, VideoOptions};

    #[test]
    fn open_save_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = MemeLibrary::open(dir.path()).unwrap();
        assert!(lib.fresh);
        let m = Meme {
            name: "a".into(),
            file: "a.png".into(),
            triggers: vec![Trigger::NoFace],
            ..Default::default()
        };
        let id = m.id;
        lib.upsert(m);
        let lib2 = MemeLibrary::open(dir.path()).unwrap();
        assert!(!lib2.fresh);
        assert_eq!(lib2.get(id).unwrap().triggers, vec![Trigger::NoFace]);
    }

    #[test]
    fn corrupt_json_is_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("library.json"), "{ nope").unwrap();
        let lib = MemeLibrary::open(dir.path()).unwrap();
        assert!(lib.memes.is_empty());
        assert!(dir.path().join("library.json.bak").exists());
    }

    #[test]
    fn verify_flags_missing_and_stale() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = MemeLibrary::open(dir.path()).unwrap();
        let missing = Meme {
            name: "gone".into(),
            file: "gone.png".into(),
            ..Default::default()
        };
        let present = Meme {
            name: "here".into(),
            file: "here.png".into(),
            ..Default::default()
        };
        std::fs::write(lib.paths.files.join("here.png"), b"x").unwrap();
        let (mid, pid) = (missing.id, present.id);
        lib.memes = vec![missing, present];
        let rebuild = lib.verify(&LibraryConfig::default());
        assert!(lib.broken.contains_key(&mid));
        assert_eq!(rebuild.len(), 1);
        assert_eq!(rebuild[0].id, pid);
        let snap = lib.snapshot();
        assert!(snap.unavailable.contains(&mid) && snap.unavailable.contains(&pid));
    }

    #[test]
    fn cleanup_removes_tmp() {
        let dir = tempfile::tempdir().unwrap();
        let paths = LibraryPaths::new(dir.path());
        paths.ensure().unwrap();
        std::fs::write(paths.cache.join("x.clip.tmp"), b"1").unwrap();
        std::fs::write(paths.cache.join("y.clip"), b"1").unwrap();
        cleanup_temp_files(&paths);
        assert!(!paths.cache.join("x.clip.tmp").exists());
        assert!(paths.cache.join("y.clip").exists());
    }

    #[test]
    fn params_hash_changes_with_trim_and_chroma() {
        let cfg = LibraryConfig::default();
        let mut m = Meme {
            file_hash: "abc".into(),
            video: Some(VideoOptions::default()),
            ..Default::default()
        };
        let h0 = clip_params_hash(&m, &cfg);
        m.video.as_mut().unwrap().trim_start_ms = 500;
        let h1 = clip_params_hash(&m, &cfg);
        assert_ne!(h0, h1);
        m.video.as_mut().unwrap().chroma_key = Some(Default::default());
        assert_ne!(h1, clip_params_hash(&m, &cfg));
        // Speed is applied at playback, not in the cache.
        let h2 = clip_params_hash(&m, &cfg);
        m.video.as_mut().unwrap().speed = 2.0;
        assert_eq!(h2, clip_params_hash(&m, &cfg));
    }

    #[test]
    fn duplicate_and_remove_keep_shared_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = MemeLibrary::open(dir.path()).unwrap();
        let m = Meme {
            name: "a".into(),
            file: "a.png".into(),
            hotkey: Some("Ctrl+1".into()),
            ..Default::default()
        };
        std::fs::write(lib.paths.files.join("a.png"), b"x").unwrap();
        let id = m.id;
        lib.upsert(m);
        let copy = lib.duplicate(id).unwrap();
        assert_eq!(lib.memes.len(), 2);
        assert_eq!(lib.get(copy).unwrap().hotkey, None);
        lib.remove(id);
        assert!(lib.paths.files.join("a.png").exists());
        lib.remove(copy);
        assert!(!lib.paths.files.join("a.png").exists());
    }

    #[test]
    fn hotkey_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = MemeLibrary::open(dir.path()).unwrap();
        let a = Meme {
            hotkey: Some("Ctrl+1".into()),
            ..Default::default()
        };
        let b = Meme::default();
        let (aid, bid) = (a.id, b.id);
        lib.memes = vec![a, b];
        assert_eq!(lib.hotkey_conflict(bid, "ctrl+1").map(|m| m.id), Some(aid));
        assert!(lib.hotkey_conflict(aid, "Ctrl+1").is_none());
    }
}
