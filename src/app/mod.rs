//! egui application: preview on the left, sidebar on the right, meme library
//! as a full panel in place of the preview.

mod categories;
#[cfg(any(windows, target_os = "macos"))]
mod desktop;
mod library;
mod main_view;
mod mini;
mod sidebar;
mod textures;
mod theme;
mod upload;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Color32, Key, Modifiers, TextureHandle, TextureOptions};
use parking_lot::RwLock;
use uuid::Uuid;

use crate::config::{Config, LibraryConfig};
use crate::i18n::tr;
use crate::memes::import::{ImportEvent, Importer};
use crate::memes::model::Meme;
use crate::memes::{bundle, MemeLibrary};
use crate::pipeline::capture::CameraDevice;
use crate::pipeline::{InputSource, Pipeline, Shared};
use crate::platform::{self, VirtualCamStatus};
use crate::selector::ManualChoice;
use categories::Category;
use textures::{EditorPreview, ThumbCache};

pub struct AppInit {
    pub config: Config,
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub library: MemeLibrary,
    pub input: Option<PathBuf>,
    /// File the second instance touches to bring this window to front.
    pub activation_file: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Main,
    Library,
}

#[derive(Clone, Debug)]
struct ImportProgress {
    name: String,
    fraction: f32,
    meme: Option<Uuid>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Info,
    Error,
}

struct Toast {
    at: Instant,
    text: String,
    level: Level,
}

pub struct MemeCamApp {
    pipeline: Pipeline,
    shared: Arc<Shared>,
    config: Config,
    saved_config: Config,
    config_path: PathBuf,
    config_changed_at: Option<Instant>,
    data_dir: PathBuf,
    library: MemeLibrary,
    importer: Importer,
    lib_cfg: Arc<RwLock<LibraryConfig>>,
    imports: BTreeMap<u64, ImportProgress>,
    toasts: Vec<Toast>,
    preview_tex: Option<TextureHandle>,
    preview_seq_seen: u64,
    preview_size: [usize; 2],
    thumbs: ThumbCache,
    cameras: Vec<CameraDevice>,
    input: InputSource,
    vcam: VirtualCamStatus,
    last_vcam_check: Instant,
    sys: sysinfo::System,
    pid: Option<sysinfo::Pid>,
    last_sys: Instant,
    view: View,
    lib_ui: library::LibraryUi,
    editor_preview: EditorPreview,
    /// Emotion/gesture picked in manual mode (for highlighting).
    manual_cat: Option<Category>,
    mini_mode: bool,
    mini: mini::MiniState,
    upload: Option<upload::UploadState>,
    /// Import job → category whose primary meme it becomes.
    pending_primary: HashMap<u64, Category>,
    activation_file: PathBuf,
    last_activation_check: Instant,
    pending_bundle: Option<PathBuf>,
    dev_shot: Option<DevScreenshot>,
    #[cfg(any(windows, target_os = "macos"))]
    tray: Option<desktop::Tray>,
    #[cfg(any(windows, target_os = "macos"))]
    global_keys: Option<desktop::GlobalHotkeys>,
}

impl MemeCamApp {
    pub fn new(cc: &eframe::CreationContext<'_>, init: AppInit) -> anyhow::Result<Self> {
        let AppInit {
            config,
            config_path,
            data_dir,
            mut library,
            input,
            activation_file,
        } = init;
        theme::install(&cc.egui_ctx);
        let lang = config
            .ui
            .lang
            .as_deref()
            .map(crate::i18n::Lang::from_code)
            .unwrap_or_else(crate::i18n::Lang::system);
        crate::i18n::set_lang(lang);
        let lib_cfg = Arc::new(RwLock::new(config.library.clone()));
        let rebuild = library.verify(&config.library);
        let shared = Shared::new(config.clone(), library.snapshot(), platform::assets_dir());
        let ctx = cc.egui_ctx.clone();
        shared.set_repaint(Arc::new(move || ctx.request_repaint()));
        let input_source = match &input {
            Some(p) => InputSource::File(p.clone()),
            None => InputSource::Camera(config.camera_device.clone()),
        };
        platform::request_camera_permission();
        let pipeline = Pipeline::start(shared.clone(), input_source.clone())?;
        let ctx = cc.egui_ctx.clone();
        let mut importer = Importer::start(
            library.paths.clone(),
            lib_cfg.clone(),
            Arc::new(move || ctx.request_repaint()),
        );
        for m in rebuild {
            tracing::info!("rebuilding cache for '{}'", m.name);
            importer.rebuild(m);
        }
        let fresh = library.fresh;
        let mut app = Self {
            pipeline,
            shared,
            saved_config: config.clone(),
            config,
            config_path,
            config_changed_at: None,
            data_dir,
            library,
            importer,
            lib_cfg,
            imports: BTreeMap::new(),
            toasts: Vec::new(),
            preview_tex: None,
            preview_seq_seen: 0,
            preview_size: [0, 0],
            thumbs: ThumbCache::default(),
            cameras: crate::pipeline::capture::list_cameras(),
            input: input_source,
            vcam: platform::virtual_camera_status(),
            last_vcam_check: Instant::now(),
            sys: sysinfo::System::new(),
            pid: sysinfo::get_current_pid().ok(),
            last_sys: Instant::now() - Duration::from_secs(5),
            view: View::Main,
            lib_ui: library::LibraryUi::default(),
            editor_preview: EditorPreview::default(),
            manual_cat: None,
            mini_mode: false,
            mini: mini::MiniState::default(),
            upload: None,
            pending_primary: HashMap::new(),
            activation_file,
            last_activation_check: Instant::now(),
            pending_bundle: None,
            dev_shot: DevScreenshot::from_env(),
            #[cfg(any(windows, target_os = "macos"))]
            tray: desktop::Tray::new(&cc.egui_ctx)
                .map_err(|e| tracing::warn!("tray icon unavailable: {e:#}"))
                .ok(),
            #[cfg(any(windows, target_os = "macos"))]
            global_keys: desktop::GlobalHotkeys::new(&cc.egui_ctx)
                .map_err(|e| tracing::warn!("global hotkeys unavailable: {e:#}"))
                .ok(),
        };
        if fresh {
            app.restore_defaults();
            // Write library.json now so the starter set is not re-added on next start.
            app.library.touch();
        }
        app.publish_library();
        Ok(app)
    }

    // ------------------------------------------------------------------
    // State plumbing

    fn publish_library(&mut self) {
        let mut snap = self.library.snapshot();
        snap.preferred = categories::ALL
            .iter()
            .filter_map(|c| self.primary_of(*c))
            .collect();
        self.shared.library.store(Arc::new(snap));
    }

    // ------------------------------------------------------------------
    // Emotions/gestures ("categories") and their primary memes

    fn memes_of(&self, c: Category) -> Vec<&Meme> {
        self.library
            .memes
            .iter()
            .filter(|m| m.triggers.iter().any(|t| c.matches(t)))
            .collect()
    }

    /// The meme shown for a category: the one chosen in the UI, else the first enabled one.
    fn primary_of(&self, c: Category) -> Option<uuid::Uuid> {
        let list = self.memes_of(c);
        self.config
            .ui
            .primary
            .get(c.id())
            .filter(|id| list.iter().any(|m| m.id == **id))
            .copied()
            .or_else(|| {
                list.iter()
                    .find(|m| m.enabled)
                    .or(list.first())
                    .map(|m| m.id)
            })
    }

    fn set_primary(&mut self, c: Category, id: uuid::Uuid) {
        self.config.ui.primary.insert(c.id().to_owned(), id);
        self.config_changed();
        self.publish_library();
    }

    /// Manual mode + this emotion's meme on air (or nothing if it has none).
    fn pick_category(&mut self, c: Category) {
        self.manual_cat = Some(c);
        match self.primary_of(c) {
            Some(id) => self.set_manual(ManualChoice::Meme(id)),
            None => self.set_manual(ManualChoice::NoMeme),
        }
    }

    fn set_auto(&mut self) {
        self.manual_cat = None;
        self.set_manual(ManualChoice::Auto);
    }

    fn set_no_meme(&mut self) {
        self.manual_cat = None;
        self.set_manual(ManualChoice::NoMeme);
    }

    /// Switch to manual keeping whatever is on air now.
    fn set_manual_mode(&mut self) {
        if self.manual() != ManualChoice::Auto {
            return;
        }
        let cat = self.air_category();
        // Copy the value out first: a guard in the `match` scrutinee would stay locked
        // for the whole match, and `pipeline.set_manual` locks `on_air` again (deadlock).
        let on_air = self.shared.on_air.lock().meme;
        match on_air {
            Some(id) => {
                self.manual_cat = cat;
                self.pipeline.set_manual(ManualChoice::Meme(id));
            }
            None => self.pipeline.set_manual(ManualChoice::NoMeme),
        }
    }

    /// Category of the meme on air (manual pick, else what is detected, else its first one).
    fn air_category(&self) -> Option<Category> {
        let id = self.shared.on_air.lock().meme?;
        let m = self.library.get(id)?;
        let cats = categories::of_meme(m);
        if let Some(c) = self.manual_cat.filter(|c| cats.contains(c)) {
            return Some(c);
        }
        let det = self.shared.detection.load_full();
        if let Some((d, _)) = categories::detected(&det).filter(|(d, _)| cats.contains(d)) {
            return Some(d);
        }
        cats.first().copied()
    }

    fn config_changed(&mut self) {
        self.config.sanitize();
        self.shared.config.store(Arc::new(self.config.clone()));
        *self.lib_cfg.write() = self.config.library.clone();
        self.config_changed_at = Some(Instant::now());
    }

    fn save_config_if_due(&mut self) {
        if let Some(t) = self.config_changed_at {
            if t.elapsed() >= Duration::from_millis(500) {
                self.config_changed_at = None;
                if self.config != self.saved_config {
                    match self.config.save(&self.config_path) {
                        Ok(()) => self.saved_config = self.config.clone(),
                        Err(e) => self.toast_err(format!("config: {e:#}")),
                    }
                }
            }
        }
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast {
            at: Instant::now(),
            text: text.into(),
            level: Level::Info,
        });
    }

    fn toast_err(&mut self, text: impl Into<String>) {
        let text = text.into();
        tracing::warn!("{text}");
        self.toasts.push(Toast {
            at: Instant::now(),
            text,
            level: Level::Error,
        });
    }

    fn manual(&self) -> ManualChoice {
        self.shared.on_air.lock().manual
    }

    fn set_manual(&mut self, c: ManualChoice) {
        self.pipeline.set_manual(c);
    }

    // ------------------------------------------------------------------
    // Library operations

    pub fn add_files(&mut self, paths: Vec<PathBuf>) {
        for p in paths {
            if crate::memes::decode::extension(&p) == bundle::EXTENSION {
                self.pending_bundle = Some(p);
                continue;
            }
            if !crate::memes::decode::is_supported(&p) {
                self.toast_err(format!(
                    "{}: {}",
                    p.display(),
                    crate::memes::decode::DecodeError::Unsupported(String::new())
                ));
                continue;
            }
            let job = self.importer.add_file(p.clone(), None, false);
            self.imports.insert(
                job,
                ImportProgress {
                    name: p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    fraction: 0.0,
                    meme: None,
                },
            );
        }
    }

    fn pick_and_add_files(&mut self) {
        let exts: Vec<&str> = crate::memes::decode::IMAGE_EXTS
            .iter()
            .chain(crate::memes::decode::VIDEO_EXTS.iter())
            .copied()
            .collect();
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(tr().file_filter_media, &exts)
            .pick_files()
        {
            self.add_files(files);
        }
    }

    fn restore_defaults(&mut self) {
        let dir = platform::assets_dir().join("default_memes");
        let text = match std::fs::read_to_string(dir.join("defaults.json")) {
            Ok(t) => t,
            Err(e) => {
                self.toast_err(format!("default_memes: {e}"));
                return;
            }
        };
        let lib = match crate::memes::model::LibraryFile::from_json(&text) {
            Ok(l) => l,
            Err(e) => {
                self.toast_err(format!("defaults.json: {e}"));
                return;
            }
        };
        for mut m in lib.memes {
            let src = dir.join(&m.file);
            // Skip if an identical file is already in the library.
            if let Ok(h) = crate::memes::import::hash_file(&src) {
                if self.library.contains_hash(&h) {
                    continue;
                }
            }
            m.id = Uuid::new_v4();
            m.builtin = true;
            let job = self.importer.add_file(src, Some(m.clone()), false);
            self.imports.insert(
                job,
                ImportProgress {
                    name: m.name.clone(),
                    fraction: 0.0,
                    meme: None,
                },
            );
        }
    }

    fn rebuild_all(&mut self) {
        let memes: Vec<Meme> = self.library.memes.clone();
        for m in memes {
            if self.library.broken.contains_key(&m.id) {
                continue;
            }
            self.library.building.insert(m.id);
            let job = self.importer.rebuild(m.clone());
            self.imports.insert(
                job,
                ImportProgress {
                    name: m.name.clone(),
                    fraction: 0.0,
                    meme: Some(m.id),
                },
            );
        }
        self.publish_library();
    }

    fn rebuild_meme(&mut self, m: Meme) {
        self.library.building.insert(m.id);
        let job = self.importer.rebuild(m.clone());
        self.imports.insert(
            job,
            ImportProgress {
                name: m.name.clone(),
                fraction: 0.0,
                meme: Some(m.id),
            },
        );
        self.publish_library();
    }

    fn delete_memes(&mut self, ids: &[Uuid]) {
        for id in ids {
            self.library.remove(*id);
            self.thumbs.forget(*id);
            if self.lib_ui.selected == Some(*id) {
                self.lib_ui.selected = None;
            }
            self.lib_ui.multi.remove(id);
            if self.manual() == ManualChoice::Meme(*id) {
                self.set_manual(ManualChoice::NoMeme);
            }
        }
        self.publish_library();
    }

    fn export_library(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(tr().file_filter_bundle, &[bundle::EXTENSION])
            .set_file_name(format!("memes.{}", bundle::EXTENSION))
            .save_file()
        else {
            return;
        };
        match bundle::export(&self.library, &path) {
            Ok(n) => self.toast(format!("{}: {n} → {}", tr().exported, path.display())),
            Err(e) => self.toast_err(format!("{e:#}")),
        }
    }

    fn import_bundle(&mut self, path: &Path, replace: bool) {
        if replace {
            let ids: Vec<Uuid> = self.library.memes.iter().map(|m| m.id).collect();
            self.delete_memes(&ids);
        }
        let lib = &self.library;
        let result = bundle::unpack(path, &lib.paths.incoming, &|h| lib.contains_hash(h));
        match result {
            Ok((items, skipped)) => {
                for it in items {
                    let mut m = it.meme;
                    if self.library.get(m.id).is_some() {
                        m.id = Uuid::new_v4();
                    }
                    if let Some(hk) = m.hotkey.clone() {
                        if self.library.hotkey_conflict(m.id, &hk).is_some() {
                            m.hotkey = None;
                        }
                    }
                    let name = m.name.clone();
                    let job = self.importer.add_file(it.file, Some(m), true);
                    self.imports.insert(
                        job,
                        ImportProgress {
                            name,
                            fraction: 0.0,
                            meme: None,
                        },
                    );
                }
                if skipped > 0 {
                    self.toast(format!("{}: {skipped}", tr().bundle_skipped));
                }
            }
            Err(e) => self.toast_err(format!("{e:#}")),
        }
    }

    fn poll_imports(&mut self) {
        let mut changed = false;
        while let Ok(ev) = self.importer.events.try_recv() {
            match ev {
                ImportEvent::Started { job, name, meme } => {
                    self.imports.entry(job).or_insert(ImportProgress {
                        name,
                        fraction: 0.0,
                        meme,
                    });
                }
                ImportEvent::Progress { job, fraction } => {
                    if let Some(p) = self.imports.get_mut(&job) {
                        p.fraction = fraction;
                    }
                }
                ImportEvent::Done { job, meme, new } => {
                    self.imports.remove(&job);
                    let id = meme.id;
                    let name = meme.name.clone();
                    // Keep any edits made while the rebuild was running, but take new media info.
                    let merged = match (new, self.library.get(id)) {
                        (false, Some(cur)) => {
                            let mut m = cur.clone();
                            m.media = meme.media.clone();
                            m.kind = meme.kind;
                            m.file = meme.file.clone();
                            m.file_hash = meme.file_hash.clone();
                            if let (Some(v), Some(nv)) = (m.video.as_mut(), meme.video.as_ref()) {
                                if v.trim_end_ms == 0 {
                                    v.trim_end_ms = nv.trim_end_ms;
                                }
                            } else if m.video.is_none() {
                                m.video = meme.video.clone();
                            }
                            m
                        }
                        (false, None) => continue, // deleted meanwhile
                        _ => *meme,
                    };
                    self.library.upsert(merged);
                    if let Some(c) = self.pending_primary.remove(&job) {
                        self.config.ui.primary.insert(c.id().to_owned(), id);
                        self.config_changed();
                    }
                    self.thumbs.forget(id);
                    self.editor_preview.invalidate(id);
                    if new {
                        self.toast(format!("{}: {name}", tr().import_done));
                    }
                    changed = true;
                }
                ImportEvent::Failed {
                    job,
                    name,
                    meme,
                    error,
                } => {
                    self.imports.remove(&job);
                    if let Some(id) = meme {
                        self.library.building.remove(&id);
                        self.library.broken.insert(id, error.clone());
                        changed = true;
                    }
                    self.toast_err(format!("{} «{name}»: {error}", tr().import_failed));
                }
            }
        }
        if changed {
            self.publish_library();
        }
    }

    // ------------------------------------------------------------------
    // Periodic work

    fn periodic(&mut self, ctx: &egui::Context) {
        if self.last_sys.elapsed() >= Duration::from_secs(1) {
            self.last_sys = Instant::now();
            if let Some(pid) = self.pid {
                self.sys.refresh_processes_specifics(
                    sysinfo::ProcessesToUpdate::Some(&[pid]),
                    true,
                    sysinfo::ProcessRefreshKind::nothing()
                        .with_cpu()
                        .with_memory(),
                );
                if let Some(p) = self.sys.process(pid) {
                    let cores = std::thread::available_parallelism()
                        .map(|n| n.get())
                        .unwrap_or(1) as f32;
                    self.shared
                        .stats
                        .set_process(p.cpu_usage() / cores, p.memory() as f32 / (1024.0 * 1024.0));
                }
            }
        }
        if self.last_vcam_check.elapsed() >= Duration::from_secs(3) {
            self.last_vcam_check = Instant::now();
            self.vcam = platform::virtual_camera_status();
        }
        if self.last_activation_check.elapsed() >= Duration::from_millis(700) {
            self.last_activation_check = Instant::now();
            if self.activation_file.exists() {
                let _ = std::fs::remove_file(&self.activation_file);
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        self.toasts.retain(|t| {
            t.at.elapsed() < Duration::from_secs(if t.level == Level::Error { 10 } else { 4 })
        });
        self.save_config_if_due();
    }

    // ------------------------------------------------------------------
    // Hotkeys

    fn handle_hotkeys(&mut self, ctx: &egui::Context) {
        if self.lib_ui.capturing_hotkey {
            return;
        }
        let events: Vec<(Key, Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        let typing = ctx.egui_wants_keyboard_input();
        for (key, mods) in events {
            // ⌘M / Ctrl+M: mini menu.
            if key == Key::M && mods.command && !mods.shift && !mods.alt {
                if self.mini_mode {
                    self.exit_mini(ctx);
                } else {
                    self.enter_mini();
                }
                continue;
            }
            if key == Key::Escape {
                if self.upload.is_some() {
                    self.upload = None;
                } else if self.view == View::Library {
                    self.view = View::Main;
                }
                continue;
            }
            if typing || self.upload.is_some() {
                continue;
            }
            let combo = hotkey_string(key, mods);
            if let Some(m) = self.library.memes.iter().find(|m| {
                m.hotkey
                    .as_deref()
                    .map(|h| h.eq_ignore_ascii_case(&combo))
                    .unwrap_or(false)
            }) {
                let id = m.id;
                self.manual_cat = None;
                self.set_manual(ManualChoice::Meme(id));
                continue;
            }
            if mods.any() {
                continue;
            }
            let digit = match key {
                Key::Num0 => Some(0),
                Key::Num1 => Some(1),
                Key::Num2 => Some(2),
                Key::Num3 => Some(3),
                Key::Num4 => Some(4),
                Key::Num5 => Some(5),
                Key::Num6 => Some(6),
                Key::Num7 => Some(7),
                Key::Num8 => Some(8),
                _ => None,
            };
            match (digit, key) {
                (Some(0), _) => self.set_no_meme(),
                (Some(n), _) => {
                    if let Some(c) = Category::from_key(n) {
                        self.pick_category(c);
                    }
                }
                (None, Key::A) => self.set_auto(),
                (None, Key::M) => self.set_manual_mode(),
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------------
    // Preview

    fn update_preview_texture(&mut self, ctx: &egui::Context) {
        let seq = self
            .shared
            .preview_seq
            .load(std::sync::atomic::Ordering::Relaxed);
        if seq == self.preview_seq_seen && self.preview_tex.is_some() {
            return;
        }
        self.preview_seq_seen = seq;
        let frame = self.shared.preview.lock().clone();
        if let Some(f) = frame {
            let img = egui::ColorImage::from_rgb([f.width as usize, f.height as usize], &f.data);
            self.preview_size = [f.width as usize, f.height as usize];
            match &mut self.preview_tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => {
                    self.preview_tex =
                        Some(ctx.load_texture("preview", img, TextureOptions::LINEAR))
                }
            }
        }
    }

    fn bundle_modal(&mut self, ctx: &egui::Context) {
        let Some(path) = self.pending_bundle.clone() else {
            return;
        };
        let mut choice: Option<bool> = None;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("bundle_modal")).show(ctx, |ui| {
            ui.heading(tr().bundle_merge_q);
            ui.label(path.display().to_string());
            ui.add_space(8.0);
            if ui.button(tr().bundle_merge).clicked() {
                choice = Some(false);
            }
            if ui.button(tr().bundle_replace).clicked() {
                choice = Some(true);
            }
            if ui.button(tr().cancel).clicked() {
                cancel = true;
            }
        });
        if let Some(replace) = choice {
            self.pending_bundle = None;
            self.import_bundle(&path, replace);
        } else if cancel {
            self.pending_bundle = None;
        }
    }
}

/// "Ctrl+Shift+K" style string for a key press.
pub fn hotkey_string(key: Key, mods: Modifiers) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if mods.ctrl || (mods.command && !cfg!(target_os = "macos")) {
        parts.push("Ctrl");
    }
    if mods.mac_cmd {
        parts.push("Cmd");
    }
    if mods.alt {
        parts.push("Alt");
    }
    if mods.shift {
        parts.push("Shift");
    }
    let mut s = parts.join("+");
    if !s.is_empty() {
        s.push('+');
    }
    s.push_str(key.name());
    s
}

impl MemeCamApp {
    /// Tray menu and system-wide hotkeys; runs even while the window is hidden.
    fn desktop_events(&mut self, ctx: &egui::Context) {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let actions = self.tray.as_ref().map(|t| t.poll()).unwrap_or_default();
            for a in actions {
                match a {
                    desktop::TrayAction::Show => {
                        if self.mini_mode {
                            self.exit_mini(ctx);
                        } else {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        }
                    }
                    desktop::TrayAction::Mini => self.enter_mini(),
                    desktop::TrayAction::NoMeme => self.set_no_meme(),
                    desktop::TrayAction::Auto => self.set_auto(),
                    desktop::TrayAction::Quit => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close)
                    }
                }
            }
            if let Some(g) = &mut self.global_keys {
                g.sync(&self.library.memes, self.config.global_hotkeys);
                for id in g.poll() {
                    self.manual_cat = None;
                    self.set_manual(ManualChoice::Meme(id));
                }
            }
        }
        let _ = ctx;
    }
}

impl eframe::App for MemeCamApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.desktop_events(ctx);
        self.poll_imports();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Transparent so the frameless mini menu can have rounded corners;
        // the main window paints its own opaque panels.
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let main_visible = !minimized && !self.mini_mode;
        self.shared
            .preview_wanted
            .store(main_visible, std::sync::atomic::Ordering::Relaxed);
        self.poll_imports();
        self.periodic(&ctx);
        self.dev_screenshot(&ctx);

        if self.mini_mode {
            // Main window hidden: only the floating mini menu is drawn.
            self.mini_window(&ctx);
            if !self.mini_mode {
                ctx.request_repaint();
            }
            return;
        }
        self.mini.reset_root();
        self.handle_hotkeys(&ctx);

        let mut dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        self.upload_takes_drop(&ctx, &mut dropped);
        if !dropped.is_empty() {
            self.add_files(dropped);
        }
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty()) && self.upload.is_none();
        if !minimized {
            self.update_preview_texture(&ctx);
        }

        egui::Panel::top("titlebar")
            .exact_size(48.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_BAR)
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ui, |ui| {
                let r = ui.max_rect();
                ui.painter().hline(
                    r.x_range().expand(16.0),
                    r.bottom() - 0.5,
                    egui::Stroke::new(1.0, theme::white_a(0.06)),
                );
                self.titlebar(ui)
            });
        egui::Panel::right("sidebar")
            .exact_size(384.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(theme::BG_BAR))
            .show(ui, |ui| {
                let r = ui.max_rect();
                ui.painter().vline(
                    r.left() + 0.5,
                    r.y_range(),
                    egui::Stroke::new(1.0, theme::white_a(0.06)),
                );
                self.sidebar_ui(ui)
            });
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::new().fill(theme::BG_WINDOW).inner_margin(16.0))
            .show(ui, |ui| {
                match self.view {
                    View::Main => self.main_area(ui),
                    View::Library => self.library_ui(ui),
                }
                if hovering {
                    let r = ui.max_rect();
                    ui.painter()
                        .rect_filled(r, 12.0, Color32::from_black_alpha(170));
                    ui.painter().text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        tr().drop_hint,
                        theme::font(18.0, theme::W::Medium),
                        theme::TEXT,
                    );
                }
            });
        if self
            .dev_shot
            .as_ref()
            .map(|s| s.view.contains("mini"))
            .unwrap_or(false)
        {
            let h = mini::height(self.config.ui.mini_expanded);
            egui::Area::new(egui::Id::unique("dev_mini_preview"))
                .fixed_pos([40.0, 120.0])
                .show(&ctx, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(mini::WIDTH, h), egui::Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    self.mini_ui(&mut child, false);
                });
        }
        self.upload_modal(&ctx);
        self.bundle_modal(&ctx);
        self.library_modals(&ctx);

        if !self.imports.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.config != self.saved_config {
            let _ = self.config.save(&self.config_path);
        }
        self.importer.shutdown();
        self.pipeline.stop();
        let _ = &self.data_dir;
    }
}

/// Developer aid: `MEMECAM_SCREENSHOT=out.png` saves a window screenshot after
/// `MEMECAM_SCREENSHOT_DELAY` seconds (default 8) and exits.
/// `MEMECAM_SCREENSHOT_VIEW=library` opens the library with the first meme selected.
struct DevScreenshot {
    path: PathBuf,
    delay: Duration,
    started: Instant,
    requested: bool,
    view: String,
    done: Arc<std::sync::atomic::AtomicBool>,
}

impl DevScreenshot {
    fn from_env() -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("MEMECAM_SCREENSHOT")?);
        let delay = std::env::var("MEMECAM_SCREENSHOT_DELAY")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8.0);
        let view = std::env::var("MEMECAM_SCREENSHOT_VIEW").unwrap_or_default();
        Some(Self {
            path,
            delay: Duration::from_secs_f32(delay),
            started: Instant::now(),
            requested: false,
            view,
            done: Default::default(),
        })
    }
}

impl MemeCamApp {
    fn dev_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.dev_shot else {
            return;
        };
        // Views: library | settings | upload | mini | mini_open | en (English UI).
        let view = shot.view.clone();
        let first = shot.started.elapsed() < Duration::from_millis(300);
        if view.contains("en") && first {
            crate::i18n::set_lang(crate::i18n::Lang::En);
        }
        if view.contains("library") && self.view != View::Library {
            self.view = View::Library;
            self.lib_ui.selected = self.library.memes.first().map(|m| m.id);
        }
        if view.contains("manual") && first && self.manual() == ManualChoice::Auto {
            // Regression check for the Auto → Manual deadlock.
            self.set_manual_mode();
        }
        if view.contains("settings") {
            self.config.ui.settings_tab = true;
        }
        if view.contains("upload") && self.upload.is_none() && first {
            self.open_upload(None);
        }
        if view.contains("mini") && first {
            // eframe cannot screenshot immediate viewports: preview the mini menu inside the main window.
            self.config.ui.mini_expanded = view.contains("mini_open");
        }
        let Some(shot) = &mut self.dev_shot else {
            return;
        };
        if !shot.requested && shot.started.elapsed() >= shot.delay {
            shot.requested = true;
            let path = shot.path.clone();
            let done = shot.done.clone();
            let ctx2 = ctx.clone();
            let cb = egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.resolution();
                let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                    match buf.save(&path) {
                        Ok(()) => tracing::info!("screenshot saved to {}", path.display()),
                        Err(e) => tracing::error!("screenshot failed: {e}"),
                    }
                }
                done.store(true, std::sync::atomic::Ordering::Relaxed);
                ctx2.request_repaint();
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(cb));
        }
        if shot.done.load(std::sync::atomic::Ordering::Relaxed) {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}
