//! Right-hand sidebar: status, mode, detectors, manual meme grid, look, advanced, library.

use egui::{Color32, RichText, Vec2};
use uuid::Uuid;

use super::{MemeCamApp, View};
use crate::config::Corner;
use crate::detect::{Emotion, FacePresence, Gesture};
use crate::i18n::{corner_name, emotion_name, gesture_name, tr};
use crate::memes::model::{Meme, Trigger};
use crate::pipeline::{CameraStatus, InputSource, VirtualCamOutput};
use crate::platform::VirtualCamStatus;
use crate::selector::ManualChoice;

const THUMB: f32 = 56.0;

impl MemeCamApp {
    pub(super) fn sidebar_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.heading(RichText::new("🎭 MemeCam").strong());
        ui.separator();
        self.status_section(ui);
        ui.separator();
        self.mode_section(ui);
        ui.separator();
        self.detectors_section(ui);
        ui.separator();
        self.manual_section(ui);
        ui.separator();
        self.look_section(ui);
        ui.separator();
        self.advanced_section(ui);
        ui.separator();
        self.library_section(ui);
        ui.add_space(12.0);
    }

    fn status_section(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        ui.label(RichText::new(t.sec_status).strong());
        // Camera selection
        let current = match &self.input {
            InputSource::Camera(n) if n.is_empty() => t.camera_default.to_string(),
            InputSource::Camera(n) => n.clone(),
            InputSource::File(p) => format!(
                "📁 {}",
                p.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            ),
        };
        let mut new_input: Option<InputSource> = None;
        let mut pick_file = false;
        ui.horizontal(|ui| {
            ui.label(t.camera);
            egui::ComboBox::from_id_salt("camera_combo")
                .width(200.0)
                .selected_text(current)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(
                            matches!(&self.input, InputSource::Camera(n) if n.is_empty()),
                            t.camera_default,
                        )
                        .clicked()
                    {
                        new_input = Some(InputSource::Camera(String::new()));
                    }
                    for c in &self.cameras {
                        let sel = matches!(&self.input, InputSource::Camera(n) if *n == c.name);
                        if ui.selectable_label(sel, &c.name).clicked() {
                            new_input = Some(InputSource::Camera(c.name.clone()));
                        }
                    }
                    if ui
                        .selectable_label(matches!(self.input, InputSource::File(_)), t.camera_file)
                        .clicked()
                    {
                        pick_file = true;
                    }
                });
            if ui.small_button(t.camera_refresh).clicked() {
                self.cameras = crate::pipeline::capture::list_cameras();
            }
        });
        if pick_file {
            let exts = ["mp4", "mov", "m4v", "png", "jpg", "jpeg", "gif", "webp"];
            if let Some(p) = rfd::FileDialog::new()
                .add_filter("video/image", &exts)
                .pick_file()
            {
                new_input = Some(InputSource::File(p));
            }
        }
        if let Some(i) = new_input {
            if let InputSource::Camera(name) = &i {
                self.config.camera_device = name.clone();
                self.config_changed();
            }
            self.input = i.clone();
            self.pipeline.use_input(i);
        }

        let status = self.shared.camera_status.lock().clone();
        let (color, text, retry) = match &status {
            CameraStatus::Starting => (Color32::GRAY, t.cam_starting.to_string(), false),
            CameraStatus::Live(n) => (
                Color32::LIGHT_GREEN,
                format!("• {} ({n})", t.cam_live),
                false,
            ),
            CameraStatus::File(n) => (
                Color32::LIGHT_GREEN,
                format!("• {} ({n})", t.cam_file),
                false,
            ),
            CameraStatus::NoCamera => (
                Color32::from_rgb(255, 180, 80),
                t.cam_none.to_string(),
                true,
            ),
            CameraStatus::Busy(_) => (
                Color32::from_rgb(255, 120, 110),
                t.cam_busy.to_string(),
                true,
            ),
            CameraStatus::Disconnected(_) => (
                Color32::from_rgb(255, 120, 110),
                t.cam_disconnected.to_string(),
                true,
            ),
            CameraStatus::Error(e) => (
                Color32::from_rgb(255, 120, 110),
                format!("{}: {e}", t.cam_error),
                true,
            ),
        };
        ui.colored_label(color, text);
        if retry && ui.button(t.retry).clicked() {
            self.cameras = crate::pipeline::capture::list_cameras();
            self.pipeline.retry_camera();
        }

        // Virtual camera
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{}:", t.vcam));
            let out = self.shared.virtual_cam.lock().clone();
            match (&self.vcam, out) {
                (VirtualCamStatus::NotSupported, _) => {
                    ui.label(t.vcam_mac);
                }
                (VirtualCamStatus::Installed, VirtualCamOutput::Failed(e)) => {
                    ui.colored_label(Color32::from_rgb(255, 180, 80), t.vcam_failed)
                        .on_hover_text(e);
                }
                (VirtualCamStatus::Installed, _) => {
                    ui.colored_label(Color32::LIGHT_GREEN, t.vcam_ok);
                }
                (VirtualCamStatus::NotInstalled, _) => {
                    ui.colored_label(Color32::from_rgb(255, 180, 80), t.vcam_not_installed);
                    if ui.button(t.vcam_install).clicked() {
                        match crate::platform::install_virtual_camera() {
                            Ok(()) => self.toast(t.vcam_install_started),
                            Err(e) => self.toast_err(format!("{e:#}")),
                        }
                    }
                }
                (VirtualCamStatus::DllMissing, _) => {
                    ui.colored_label(Color32::from_rgb(255, 120, 110), t.vcam_dll_missing);
                }
            }
        });
        if self.vcam != VirtualCamStatus::NotSupported {
            ui.label(RichText::new(t.vcam_hint).small().weak());
        }

        let s = self.shared.stats.view();
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} {:.0} fps", t.out_fps, s.out_fps));
            ui.label(format!("· {} {:.1} Гц", t.det_fps, s.det_fps));
            ui.label(format!("· {} {:.0}%", t.cpu, s.cpu_pct));
            ui.label(format!("· {} {:.0} МБ", t.ram, s.mem_mb));
        });
    }

    fn mode_section(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        let manual = self.manual();
        let on_air = self.shared.on_air.lock().clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new(t.sec_mode).strong());
            if ui
                .selectable_label(manual == ManualChoice::Auto, t.mode_auto)
                .clicked()
            {
                self.set_manual(ManualChoice::Auto);
            }
            if ui
                .selectable_label(manual != ManualChoice::Auto, t.mode_manual)
                .clicked()
                && manual == ManualChoice::Auto
            {
                let c = on_air
                    .meme
                    .map(ManualChoice::Meme)
                    .unwrap_or(ManualChoice::NoMeme);
                self.set_manual(c);
            }
        });
        let name = on_air
            .meme
            .and_then(|id| self.library.get(id))
            .map(|m| m.name.clone())
            .unwrap_or_else(|| t.on_air_none.to_string());
        ui.label(format!("{}: {name}", t.on_air));
    }

    fn detectors_section(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        ui.label(RichText::new(t.sec_detectors).strong());
        let mut changed = false;
        changed |= ui
            .checkbox(&mut self.config.detection.emotions_enabled, t.det_emotions)
            .changed();
        changed |= ui
            .checkbox(&mut self.config.detection.gestures_enabled, t.det_gestures)
            .changed();
        if changed {
            self.config_changed();
        }
        if !self.config.detection.emotions_enabled && !self.config.detection.gestures_enabled {
            ui.label(RichText::new(t.det_off_hint).small().weak());
        }
        let det = self.shared.detection.load_full();
        if self.config.detection.emotions_enabled {
            ui.horizontal(|ui| {
                ui.label("😶");
                match (det.emotion, det.presence) {
                    (Some((e, c)), _) => {
                        ui.label(format!("{} {}", e.icon(), emotion_name(e)));
                        ui.add(
                            egui::ProgressBar::new(c)
                                .desired_width(90.0)
                                .text(format!("{:.0}%", c * 100.0)),
                        );
                    }
                    (None, FacePresence::Absent) | (None, FacePresence::Unknown)
                        if det.face.is_none() =>
                    {
                        ui.label(RichText::new(t.det_face_none).weak());
                    }
                    _ => {
                        ui.label("…");
                    }
                }
            });
            if let Some(e) = &det.emotion_error {
                ui.colored_label(
                    Color32::from_rgb(255, 120, 110),
                    format!("{}: {e}", t.det_loading_failed),
                );
            }
        }
        if self.config.detection.gestures_enabled {
            ui.horizontal(|ui| {
                ui.label("✋");
                match det.gesture.or(det.gesture_raw) {
                    Some(g) => {
                        let held = det.gesture.is_some();
                        let txt = format!("{} {}", g.icon(), gesture_name(g));
                        if held {
                            ui.label(RichText::new(txt).strong());
                        } else {
                            ui.label(RichText::new(txt).weak());
                        }
                    }
                    None => {
                        ui.label(RichText::new(t.det_no_gesture).weak());
                    }
                }
            });
            if let Some(e) = &det.gesture_error {
                ui.colored_label(
                    Color32::from_rgb(255, 120, 110),
                    format!("{}: {e}", t.det_loading_failed),
                );
            }
        }
        ui.checkbox(&mut self.show_debug, t.show_debug);
    }

    fn manual_section(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        ui.label(RichText::new(t.sec_manual).strong());
        let manual = self.manual();
        ui.horizontal(|ui| {
            let no = ui.add_sized(
                [150.0, 34.0],
                egui::Button::new(RichText::new(t.no_meme).size(16.0))
                    .selected(manual == ManualChoice::NoMeme),
            );
            if no.clicked() {
                self.set_manual(ManualChoice::NoMeme);
            }
            let auto = ui.add_sized(
                [110.0, 34.0],
                egui::Button::new(RichText::new(t.auto_btn).size(16.0))
                    .selected(manual == ManualChoice::Auto),
            );
            if auto.clicked() {
                self.set_manual(ManualChoice::Auto);
            }
        });

        let memes: Vec<Meme> = self.library.memes.clone();
        let mut emotions: Vec<(Emotion, Vec<&Meme>)> =
            Emotion::ALL.iter().map(|e| (*e, Vec::new())).collect();
        let mut gestures: Vec<(Gesture, Vec<&Meme>)> =
            Gesture::ALL.iter().map(|g| (*g, Vec::new())).collect();
        let mut other: Vec<&Meme> = Vec::new();
        let mut manual_only: Vec<&Meme> = Vec::new();
        for m in &memes {
            if m.triggers.is_empty() {
                manual_only.push(m);
                continue;
            }
            let mut placed = false;
            for tr_ in &m.triggers {
                match tr_ {
                    Trigger::Emotion { emotion, .. } => {
                        if let Some(slot) = emotions.iter_mut().find(|(e, _)| e == emotion) {
                            if !slot.1.iter().any(|x| x.id == m.id) {
                                slot.1.push(m);
                            }
                            placed = true;
                        }
                    }
                    Trigger::Gesture { gesture } | Trigger::Combo { gesture, .. } => {
                        if let Some(slot) = gestures.iter_mut().find(|(g, _)| g == gesture) {
                            if !slot.1.iter().any(|x| x.id == m.id) {
                                slot.1.push(m);
                            }
                            placed = true;
                        }
                    }
                    Trigger::NoFace => {}
                }
            }
            if !placed {
                other.push(m);
            }
        }
        let mut clicked: Option<Uuid> = None;
        egui::CollapsingHeader::new(t.group_emotions)
            .default_open(true)
            .show(ui, |ui| {
                for (e, list) in &emotions {
                    if list.is_empty() {
                        continue;
                    }
                    ui.label(format!("{} {}", e.icon(), emotion_name(*e)));
                    if let Some(id) = self.thumb_row(ui, list, manual) {
                        clicked = Some(id);
                    }
                }
            });
        egui::CollapsingHeader::new(t.group_gestures)
            .default_open(true)
            .show(ui, |ui| {
                for (g, list) in &gestures {
                    if list.is_empty() {
                        continue;
                    }
                    ui.label(format!("{} {}", g.icon(), gesture_name(*g)));
                    if let Some(id) = self.thumb_row(ui, list, manual) {
                        clicked = Some(id);
                    }
                }
            });
        if !other.is_empty() {
            egui::CollapsingHeader::new(t.group_other)
                .default_open(true)
                .show(ui, |ui| {
                    if let Some(id) = self.thumb_row(ui, &other, manual) {
                        clicked = Some(id);
                    }
                });
        }
        if !manual_only.is_empty() {
            egui::CollapsingHeader::new(t.group_manual)
                .default_open(true)
                .show(ui, |ui| {
                    if let Some(id) = self.thumb_row(ui, &manual_only, manual) {
                        clicked = Some(id);
                    }
                });
        }
        if let Some(id) = clicked {
            self.set_manual(ManualChoice::Meme(id));
        }
        ui.label(RichText::new(t.hotkeys_hint).small().weak());
    }

    /// Wrapped row of clickable thumbnails; returns the clicked meme.
    pub(super) fn thumb_row(
        &mut self,
        ui: &mut egui::Ui,
        memes: &[&Meme],
        manual: ManualChoice,
    ) -> Option<Uuid> {
        let mut clicked = None;
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            for m in memes {
                let path = self.library.paths.thumb(m.id);
                let tex = self.thumbs.get(&ctx, m.id, &path);
                let selected = manual == ManualChoice::Meme(m.id);
                let broken = self.library.broken.contains_key(&m.id);
                let resp = match tex {
                    Some(tex) => ui.add(
                        egui::Button::image(
                            egui::Image::new(&tex)
                                .fit_to_exact_size(Vec2::splat(THUMB))
                                .maintain_aspect_ratio(true),
                        )
                        .selected(selected),
                    ),
                    None => ui.add_sized(
                        [THUMB + 8.0, THUMB + 8.0],
                        egui::Button::new(if broken { "⚠" } else { "…" }).selected(selected),
                    ),
                };
                let mut hover = m.name.clone();
                if let Some(h) = &m.hotkey {
                    hover.push_str(&format!(" [{h}]"));
                }
                if !m.enabled {
                    hover.push_str(" (вимкнено)");
                }
                if resp.on_hover_text(hover).clicked() && !broken {
                    clicked = Some(m.id);
                }
            }
        });
        clicked
    }

    fn look_section(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        ui.label(RichText::new(t.sec_look).strong());
        let mut changed = false;
        let o = &mut self.config.overlay;
        egui::ComboBox::from_label(t.corner)
            .selected_text(corner_name(o.corner))
            .show_ui(ui, |ui| {
                for c in Corner::ALL {
                    changed |= ui
                        .selectable_value(&mut o.corner, c, corner_name(c))
                        .changed();
                }
            });
        changed |= ui
            .add(
                egui::Slider::new(&mut o.size_pct, 5.0..=80.0)
                    .text(t.size)
                    .integer(),
            )
            .changed();
        changed |= ui
            .add(
                egui::Slider::new(&mut o.margin_pct, 0.0..=20.0)
                    .text(t.margin)
                    .integer(),
            )
            .changed();
        let mut fade = o.fade_ms > 0;
        if ui.checkbox(&mut fade, t.fade).changed() {
            o.fade_ms = if fade { 150 } else { 0 };
            changed = true;
        }
        changed |= ui.checkbox(&mut o.video_frame, t.video_frame).changed();
        changed |= ui
            .checkbox(&mut o.show_on_neutral, t.show_neutral)
            .changed();
        changed |= ui
            .checkbox(&mut self.config.mirror_output, t.mirror)
            .on_hover_text(t.mirror_hint)
            .changed();
        ui.label(RichText::new(t.mirror_hint).small().weak());
        changed |= ui
            .checkbox(&mut self.config.big_preview, t.big_preview)
            .changed();
        if changed {
            self.config_changed();
        }
    }

    fn advanced_section(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        let mut changed = false;
        let mut rebuild = false;
        let mut restore = false;
        let mut export = false;
        let mut import = false;
        egui::CollapsingHeader::new(RichText::new(t.sec_advanced).strong())
            .default_open(false)
            .show(ui, |ui| {
                let d = &mut self.config.detection;
                changed |= ui
                    .add(
                        egui::Slider::new(&mut d.min_confidence, 0.1..=0.95).text(t.min_confidence),
                    )
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut d.switch_margin, 0.0..=0.5).text(t.switch_margin))
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut d.min_display_ms, 0..=5000)
                            .step_by(100.0)
                            .text(t.min_display),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut d.gesture_hold_ms, 0..=2000)
                            .step_by(50.0)
                            .text(t.gesture_hold),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut d.no_face_hold_ms, 200..=10000)
                            .step_by(100.0)
                            .text(t.no_face_hold),
                    )
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut d.rate_hz, 2..=15).text(t.rate))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut d.smoothing_window, 1..=15).text(t.smoothing))
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut d.analysis_width, 160..=1280)
                            .step_by(32.0)
                            .text(t.analysis_width),
                    )
                    .changed();
                let res = (self.config.output_width, self.config.output_height);
                egui::ComboBox::from_label(t.resolution)
                    .selected_text(format!("{}×{}", res.0, res.1))
                    .show_ui(ui, |ui| {
                        for (w, h) in [(1280u32, 720u32), (640, 480), (640, 360)] {
                            if ui
                                .selectable_label(res == (w, h), format!("{w}×{h}"))
                                .clicked()
                            {
                                self.config.output_width = w;
                                self.config.output_height = h;
                                changed = true;
                            }
                        }
                    });
                changed |= ui
                    .add(
                        egui::Slider::new(&mut self.config.output_fps, 10..=30)
                            .text(t.output_fps_label),
                    )
                    .changed();
                ui.separator();
                ui.label(RichText::new(t.lib_limits).strong());
                let l = &mut self.config.library;
                changed |= ui
                    .add(egui::Slider::new(&mut l.max_import_mb, 10..=1000).text(t.max_import))
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut l.max_clip_side_px, 160..=720)
                            .step_by(16.0)
                            .text(t.clip_side),
                    )
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut l.max_clip_fps, 5..=30).text(t.clip_fps))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut l.max_clip_seconds, 2..=30).text(t.clip_seconds))
                    .changed();
                rebuild = ui.button(t.rebuild_cache).clicked();
                ui.separator();
                if cfg!(any(windows, target_os = "macos")) {
                    changed |= ui
                        .checkbox(&mut self.config.global_hotkeys, t.global_hotkeys)
                        .changed();
                }
                ui.separator();
                restore = ui.button(t.restore_defaults).clicked();
                export = ui.button(t.export_lib).clicked();
                import = ui.button(t.import_lib).clicked();
                if ui.button(t.open_data_dir).clicked() {
                    crate::platform::reveal_in_file_manager(&self.library.paths.library_json());
                }
            });
        if changed {
            self.config_changed();
        }
        if rebuild {
            self.rebuild_all();
        }
        if restore {
            self.toast(t.defaults_restored);
            self.restore_defaults();
        }
        if export {
            self.export_library();
        }
        if import {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter(t.file_filter_bundle, &[crate::memes::bundle::EXTENSION])
                .pick_file()
            {
                self.pending_bundle = Some(p);
            }
        }
    }

    fn library_section(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        ui.label(RichText::new(t.sec_library).strong());
        ui.horizontal(|ui| {
            let label = if self.view == View::Library {
                t.back_to_preview
            } else {
                t.manage_memes
            };
            if ui.button(label).clicked() {
                self.view = if self.view == View::Library {
                    View::Main
                } else {
                    View::Library
                };
            }
            if ui.button(t.add_meme).clicked() {
                self.pick_and_add_files();
            }
        });
        for p in self.imports.values() {
            ui.add(
                egui::ProgressBar::new(p.fraction)
                    .desired_width(280.0)
                    .text(format!("{} {}", tr().importing, p.name)),
            );
        }
        ui.label(RichText::new(t.audio_hint).small().weak());
    }
}
