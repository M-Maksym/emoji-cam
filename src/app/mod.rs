//! egui application: preview on the left, sidebar on the right, meme library
//! as a full panel in place of the preview.

#[cfg(any(windows, target_os = "macos"))]
mod desktop;
mod library;
mod sidebar;
mod textures;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Color32, Key, Modifiers, Rect, Stroke, TextureHandle, TextureOptions, Vec2};
use parking_lot::RwLock;
use uuid::Uuid;

use crate::config::{Config, LibraryConfig};
use crate::detect::Emotion;
use crate::i18n::tr;
use crate::memes::import::{ImportEvent, Importer};
use crate::memes::model::{Meme, Trigger};
use crate::memes::{bundle, MemeLibrary};
use crate::pipeline::capture::CameraDevice;
use crate::pipeline::{InputSource, Pipeline, Shared};
use crate::platform::{self, VirtualCamStatus};
use crate::selector::ManualChoice;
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
    show_debug: bool,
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
            show_debug: false,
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
        self.shared.library.store(Arc::new(self.library.snapshot()));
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
        if ctx.egui_wants_keyboard_input() || self.lib_ui.capturing_hotkey {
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
        for (key, mods) in events {
            let combo = hotkey_string(key, mods);
            if let Some(m) = self.library.memes.iter().find(|m| {
                m.hotkey
                    .as_deref()
                    .map(|h| h.eq_ignore_ascii_case(&combo))
                    .unwrap_or(false)
            }) {
                let id = m.id;
                self.set_manual(ManualChoice::Meme(id));
                continue;
            }
            if mods.any() {
                continue;
            }
            let emotion = match key {
                Key::Num1 => Some(Emotion::Happy),
                Key::Num2 => Some(Emotion::Sad),
                Key::Num3 => Some(Emotion::Angry),
                Key::Num4 => Some(Emotion::Surprised),
                Key::Num5 => Some(Emotion::Neutral),
                _ => None,
            };
            if let Some(e) = emotion {
                let found = self.library.memes.iter().find(|m| {
                    m.enabled
                        && m.triggers
                            .iter()
                            .any(|t| matches!(t, Trigger::Emotion { emotion, .. } if *emotion == e))
                });
                if let Some(m) = found {
                    let id = m.id;
                    self.set_manual(ManualChoice::Meme(id));
                }
            } else if key == Key::Num0 {
                self.set_manual(ManualChoice::NoMeme);
            } else if key == Key::A {
                self.set_manual(ManualChoice::Auto);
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

    fn preview_panel(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        let Some(tex) = &self.preview_tex else {
            ui.centered_and_justified(|ui| ui.spinner());
            return;
        };
        let [w, h] = self.preview_size;
        let aspect = w.max(1) as f32 / h.max(1) as f32;
        let max = if self.config.big_preview {
            avail
        } else {
            avail.min(Vec2::new(w as f32, h as f32))
        };
        let mut size = Vec2::new(max.x, max.x / aspect);
        if size.y > max.y {
            size = Vec2::new(max.y * aspect, max.y);
        }
        ui.vertical_centered(|ui| {
            let resp = ui.add(egui::Image::new(tex).fit_to_exact_size(size));
            if self.show_debug {
                self.draw_debug(ui, resp.rect);
            }
        });
    }

    /// Face box and hand landmarks over the preview (mapped through the cover crop).
    fn draw_debug(&self, ui: &egui::Ui, rect: Rect) {
        let det = self.shared.detection.load_full();
        let Some(cam) = self.shared.latest.load_full() else {
            return;
        };
        let (cw, ch) = (cam.frame.width, cam.frame.height);
        let (ow, oh) = (self.config.output_width, self.config.output_height);
        let (cx, cy, crw, crh) = crate::imgops::cover_crop(cw, ch, ow, oh);
        let mirror = self.config.mirror_output;
        let map = |x: f32, y: f32| -> egui::Pos2 {
            let mut u = (x - cx as f32) / crw as f32;
            let v = (y - cy as f32) / crh as f32;
            if mirror {
                u = 1.0 - u;
            }
            egui::pos2(
                rect.left() + u * rect.width(),
                rect.top() + v * rect.height(),
            )
        };
        let painter = ui.painter_at(rect);
        if let Some(f) = det.face {
            let a = map(f.x, f.y);
            let b = map(f.x + f.w, f.y + f.h);
            painter.rect_stroke(
                Rect::from_two_pos(a, b),
                4.0,
                Stroke::new(2.0, Color32::LIGHT_GREEN),
                egui::StrokeKind::Outside,
            );
            if let Some((e, c)) = det.emotion {
                painter.text(
                    Rect::from_two_pos(a, b).left_top(),
                    egui::Align2::LEFT_BOTTOM,
                    format!("{} {:.0}%", e.icon(), c * 100.0),
                    egui::FontId::proportional(18.0),
                    Color32::LIGHT_GREEN,
                );
            }
        }
        for lm in &det.hand_landmarks {
            const BONES: [(usize, usize); 20] = [
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 4),
                (0, 5),
                (5, 6),
                (6, 7),
                (7, 8),
                (5, 9),
                (9, 10),
                (10, 11),
                (11, 12),
                (9, 13),
                (13, 14),
                (14, 15),
                (15, 16),
                (13, 17),
                (17, 18),
                (18, 19),
                (19, 20),
            ];
            for (a, b) in BONES {
                if let (Some(pa), Some(pb)) = (lm.get(a), lm.get(b)) {
                    painter.line_segment(
                        [map(pa[0], pa[1]), map(pb[0], pb[1])],
                        Stroke::new(2.0, Color32::from_rgb(255, 200, 0)),
                    );
                }
            }
            if let (Some(g), Some(p)) = (det.gesture_raw, lm.first()) {
                painter.text(
                    map(p[0], p[1]),
                    egui::Align2::CENTER_TOP,
                    g.icon(),
                    egui::FontId::proportional(28.0),
                    Color32::YELLOW,
                );
            }
        }
    }

    fn toasts_ui(&mut self, ui: &mut egui::Ui) {
        for t in self.toasts.iter().rev().take(4) {
            let color = if t.level == Level::Error {
                Color32::from_rgb(255, 120, 110)
            } else {
                Color32::from_rgb(150, 220, 150)
            };
            ui.colored_label(color, &t.text);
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
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    desktop::TrayAction::NoMeme => self.set_manual(ManualChoice::NoMeme),
                    desktop::TrayAction::Auto => self.set_manual(ManualChoice::Auto),
                    desktop::TrayAction::Quit => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close)
                    }
                }
            }
            if let Some(g) = &mut self.global_keys {
                g.sync(&self.library.memes, self.config.global_hotkeys);
                for id in g.poll() {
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

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.shared.preview_wanted.store(
            !minimized && self.view == View::Main || !minimized && self.lib_ui.selected.is_some(),
            std::sync::atomic::Ordering::Relaxed,
        );
        self.poll_imports();
        self.periodic(&ctx);
        self.handle_hotkeys(&ctx);

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_files(dropped);
        }
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());

        if !minimized {
            self.update_preview_texture(&ctx);
        }

        egui::Panel::right("sidebar")
            .resizable(true)
            .default_size(340.0)
            .min_size(300.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.sidebar_ui(ui);
                    });
            });
        egui::CentralPanel::default_margins().show(ui, |ui| {
            match self.view {
                View::Main => {
                    self.toasts_ui(ui);
                    self.preview_panel(ui);
                }
                View::Library => {
                    self.toasts_ui(ui);
                    self.library_ui(ui);
                }
            }
            if hovering {
                let r = ui.max_rect();
                ui.painter()
                    .rect_filled(r, 8.0, Color32::from_black_alpha(160));
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    tr().drop_hint,
                    egui::FontId::proportional(22.0),
                    Color32::WHITE,
                );
            }
        });
        self.dev_screenshot(&ctx);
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
    library: bool,
    done: Arc<std::sync::atomic::AtomicBool>,
}

impl DevScreenshot {
    fn from_env() -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("MEMECAM_SCREENSHOT")?);
        let delay = std::env::var("MEMECAM_SCREENSHOT_DELAY")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8.0);
        let library = std::env::var("MEMECAM_SCREENSHOT_VIEW")
            .map(|v| v == "library")
            .unwrap_or(false);
        Some(Self {
            path,
            delay: Duration::from_secs_f32(delay),
            started: Instant::now(),
            requested: false,
            library,
            done: Default::default(),
        })
    }
}

impl MemeCamApp {
    fn dev_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.dev_shot else {
            return;
        };
        if shot.library && self.view != View::Library {
            self.view = View::Library;
            self.lib_ui.selected = self.library.memes.first().map(|m| m.id);
        }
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
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}
