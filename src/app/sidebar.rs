//! Sidebar from the redesign: "Memes" and "Camera & detectors" tabs.

use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use uuid::Uuid;

use super::categories::{self, Category};
use super::theme::{self, font, mono, white_a, BtnStyle, W};
use super::{MemeCamApp, View};
use crate::config::Corner;
use crate::i18n::{corner_name, tr};
use crate::memes::model::Meme;
use crate::pipeline::{CameraStatus, InputSource, VirtualCamOutput};
use crate::platform::VirtualCamStatus;
use crate::selector::ManualChoice;

const THUMB: f32 = 72.0;

/// Actions collected while drawing (applied afterwards to keep borrows simple).
enum Act {
    Pick(Category),
    Thumb(Category, Uuid),
    Add(Option<Category>),
    Edit(Uuid),
    Test(Uuid),
    Primary(Category, Uuid),
    Manual(Uuid),
}

impl MemeCamApp {
    pub(super) fn sidebar_ui(&mut self, ui: &mut Ui) {
        let t = tr();
        let full = ui.max_rect();
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.spacing_mut().item_spacing.x = 16.0;
            for (settings, label) in [(false, t.tab_memes), (true, t.tab_settings)] {
                let active = self.config.ui.settings_tab == settings;
                let g = ui.painter().layout_no_wrap(
                    label.to_owned(),
                    font(14.0, W::Medium),
                    if active { theme::TEXT } else { theme::TEXT_3 },
                );
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(g.size().x + 8.0, 38.0), Sense::click());
                ui.painter().galley(
                    Pos2::new(rect.left() + 4.0, rect.top() + 9.0),
                    g,
                    Color32::PLACEHOLDER,
                );
                if active {
                    ui.painter().rect_filled(
                        Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 2.0), rect.max),
                        0.0,
                        theme::accent(),
                    );
                }
                if resp.clicked() && !active {
                    self.config.ui.settings_tab = settings;
                    self.config_changed();
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
            }
        });
        let y = ui.cursor().top() - ui.spacing().item_spacing.y;
        ui.painter()
            .hline(full.x_range(), y, Stroke::new(1.0, white_a(0.06)));
        if self.config.ui.settings_tab {
            egui::ScrollArea::vertical()
                .id_salt("settings_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(16.0)
                        .show(ui, |ui| self.settings_tab(ui));
                });
        } else {
            self.memes_tab(ui);
        }
    }

    // ------------------------------------------------------------------ Memes tab

    fn memes_tab(&mut self, ui: &mut Ui) {
        let t = tr();
        let mut acts: Vec<Act> = Vec::new();
        // Footer (upload button) pinned to the bottom.
        egui::Panel::bottom("memes_footer")
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_BAR)
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .stroke(Stroke::new(1.0, white_a(0.06))),
            )
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let w = ui.available_width();
                if theme::button(ui, t.upload, &BtnStyle::primary().width(w)).clicked() {
                    acts.push(Act::Add(None));
                }
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(t.upload_hint)
                            .font(font(12.0, W::Regular))
                            .color(theme::TEXT_3),
                    );
                });
                for p in self.imports.values() {
                    ui.add(
                        egui::ProgressBar::new(p.fraction)
                            .desired_width(w)
                            .text(format!("{} {}", t.importing, p.name)),
                    );
                }
            });
        egui::ScrollArea::vertical()
            .id_salt("memes_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new().inner_margin(16.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 16.0;
                    for emo in [true, false] {
                        let title = if emo { t.emotions } else { t.gestures };
                        let cats: Vec<Category> = categories::ALL
                            .iter()
                            .copied()
                            .filter(|c| c.is_emotion() == emo)
                            .collect();
                        let count: usize = cats.iter().map(|c| self.memes_of(*c).len()).sum();
                        let collapsed = if emo {
                            self.config.ui.emotions_collapsed
                        } else {
                            self.config.ui.gestures_collapsed
                        };
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            if self.group_header(ui, title, count, collapsed) {
                                if emo {
                                    self.config.ui.emotions_collapsed = !collapsed;
                                } else {
                                    self.config.ui.gestures_collapsed = !collapsed;
                                }
                                self.config_changed();
                            }
                            if !collapsed {
                                for c in cats {
                                    self.category_card(ui, c, &mut acts);
                                }
                            }
                        });
                    }
                    // Memes without an emotion/gesture (manual only, "left the frame").
                    let other: Vec<Meme> = self
                        .library
                        .memes
                        .iter()
                        .filter(|m| categories::is_other(m))
                        .cloned()
                        .collect();
                    if !other.is_empty() {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            let collapsed = self.config.ui.other_collapsed;
                            if self.group_header(ui, t.other, other.len(), collapsed) {
                                self.config.ui.other_collapsed = !collapsed;
                                self.config_changed();
                            }
                            if !collapsed {
                                self.other_card(ui, &other, &mut acts);
                            }
                        });
                    }
                });
            });
        self.apply_acts(acts);
    }

    fn apply_acts(&mut self, acts: Vec<Act>) {
        for a in acts {
            match a {
                Act::Pick(c) => self.pick_category(c),
                Act::Thumb(c, id) => {
                    self.set_primary(c, id);
                    if self.manual() != ManualChoice::Auto {
                        self.manual_cat = Some(c);
                        self.set_manual(ManualChoice::Meme(id));
                    }
                }
                Act::Add(c) => self.open_upload(c),
                Act::Edit(id) => {
                    self.view = View::Library;
                    self.lib_ui.selected = Some(id);
                }
                Act::Test(id) => self.pipeline.test_meme(id),
                Act::Primary(c, id) => self.set_primary(c, id),
                Act::Manual(id) => {
                    self.manual_cat = None;
                    self.set_manual(ManualChoice::Meme(id));
                }
            }
        }
    }

    /// Collapsible group header ("▾ ЕМОЦІЇ … N мемів"). Returns true when clicked.
    fn group_header(&self, ui: &mut Ui, title: &str, count: usize, collapsed: bool) -> bool {
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
        let p = ui.painter();
        let rot = ui.ctx().animate_bool_with_time(resp.id, collapsed, 0.2);
        let c = Pos2::new(rect.left() + 6.0, rect.center().y);
        let ang = -std::f32::consts::FRAC_PI_2 * rot;
        let pts = [
            Vec2::new(-4.0, -2.0),
            Vec2::new(4.0, -2.0),
            Vec2::new(0.0, 3.0),
        ]
        .map(|v| {
            c + Vec2::new(
                v.x * ang.cos() - v.y * ang.sin(),
                v.x * ang.sin() + v.y * ang.cos(),
            )
        });
        p.add(egui::Shape::convex_polygon(
            pts.to_vec(),
            theme::TEXT_2,
            Stroke::NONE,
        ));
        p.text(
            Pos2::new(rect.left() + 20.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title.to_uppercase(),
            font(12.0, W::SemiBold),
            theme::TEXT_2,
        );
        p.text(
            rect.right_center(),
            egui::Align2::RIGHT_CENTER,
            format!("{count} {}", tr().memes_count),
            mono(12.0, false),
            theme::TEXT_2,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.clicked()
    }

    fn category_card(&mut self, ui: &mut Ui, c: Category, acts: &mut Vec<Act>) {
        let t = tr();
        let memes: Vec<Meme> = self.memes_of(c).into_iter().cloned().collect();
        let primary = self.primary_of(c);
        let det = self.shared.detection.load_full();
        let detected = categories::detected(&det)
            .map(|(d, _)| d == c)
            .unwrap_or(false);
        let on_air = self.air_category() == Some(c);
        let on_air_meme = self.shared.on_air.lock().meme;
        let frame = egui::Frame::new()
            .inner_margin(12.0)
            .corner_radius(12)
            .fill(if on_air {
                white_a(0.06)
            } else {
                white_a(0.025)
            })
            .stroke(Stroke::new(
                1.0,
                if on_air { white_a(0.14) } else { white_a(0.05) },
            ));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 10.0;
            // Header: click = put this emotion on air.
            let header = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (r, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), 4.5, theme::dot_color(c.hue()));
                ui.label(RichText::new(c.name()).font(font(14.0, W::Medium)));
                if detected {
                    theme::badge(
                        ui,
                        t.now,
                        theme::accent(),
                        theme::with_alpha(theme::accent(), 0.12),
                    );
                }
                if on_air {
                    theme::badge(
                        ui,
                        t.on_air,
                        theme::live_red_text(),
                        theme::with_alpha(theme::live_red(), 0.15),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(k) = c.key() {
                        theme::kbd(ui, &k.to_string());
                    }
                });
            });
            let hr = header.response.interact(Sense::click());
            if hr.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if hr.clicked() {
                acts.push(Act::Pick(c));
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                for m in &memes {
                    let ring = (primary == Some(m.id)).then(|| {
                        if on_air && on_air_meme == Some(m.id) {
                            theme::live_red()
                        } else {
                            theme::accent()
                        }
                    });
                    let resp = self.thumb(ui, m, THUMB, ring, c.hue());
                    if resp.clicked() {
                        acts.push(Act::Thumb(c, m.id));
                    }
                    resp.context_menu(|ui| {
                        if ui.button(t.thumb_primary).clicked() {
                            acts.push(Act::Primary(c, m.id));
                            ui.close();
                        }
                        if ui.button(t.thumb_test).clicked() {
                            acts.push(Act::Test(m.id));
                            ui.close();
                        }
                        if ui.button(t.thumb_edit).clicked() {
                            acts.push(Act::Edit(m.id));
                            ui.close();
                        }
                    });
                }
                if add_tile(ui, THUMB, memes.is_empty()).clicked() {
                    acts.push(Act::Add(Some(c)));
                }
            });
        });
    }

    fn other_card(&mut self, ui: &mut Ui, memes: &[Meme], acts: &mut Vec<Act>) {
        let t = tr();
        let on_air = self.shared.on_air.lock().meme;
        egui::Frame::new()
            .inner_margin(12.0)
            .corner_radius(12)
            .fill(white_a(0.025))
            .stroke(Stroke::new(1.0, white_a(0.05)))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                    for m in memes {
                        let ring = (on_air == Some(m.id)).then(theme::live_red);
                        let resp = self.thumb(ui, m, THUMB, ring, None);
                        if resp.clicked() {
                            acts.push(Act::Manual(m.id));
                        }
                        resp.context_menu(|ui| {
                            if ui.button(t.thumb_test).clicked() {
                                acts.push(Act::Test(m.id));
                                ui.close();
                            }
                            if ui.button(t.thumb_edit).clicked() {
                                acts.push(Act::Edit(m.id));
                                ui.close();
                            }
                        });
                    }
                });
            });
    }

    /// Rounded meme thumbnail with optional selection ring (`0 0 0 2px bg, 0 0 0 4px ring`).
    pub(super) fn thumb(
        &mut self,
        ui: &mut Ui,
        m: &Meme,
        size: f32,
        ring: Option<Color32>,
        hue: Option<f32>,
    ) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
        let ctx = ui.ctx().clone();
        let tex = self.thumbs.get(&ctx, m.id, &self.library.paths.thumb(m.id));
        let p = ui.painter();
        if let Some(rc) = ring {
            p.rect_stroke(
                rect.expand(3.0),
                CornerRadius::same(13),
                Stroke::new(2.0, rc),
                StrokeKind::Middle,
            );
        }
        p.rect_filled(rect, CornerRadius::same(10), theme::tone(hue));
        match tex {
            Some(tex) => theme::paint_cover(p, rect, &tex, 10, Color32::WHITE),
            None => {
                let label = if self.library.broken.contains_key(&m.id) {
                    "⚠"
                } else {
                    "…"
                };
                p.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    font(18.0, W::Regular),
                    theme::MEME_TEXT,
                );
            }
        }
        if !m.enabled {
            p.rect_filled(rect, CornerRadius::same(10), theme::rgba(0, 0, 0, 0.5));
        }
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let mut hover = m.name.clone();
        if let Some(h) = &m.hotkey {
            hover.push_str(&format!("  [{h}]"));
        }
        resp.on_hover_text(hover)
    }

    // ------------------------------------------------------------------ Settings tab

    fn settings_tab(&mut self, ui: &mut Ui) {
        let t = tr();
        ui.spacing_mut().item_spacing.y = 8.0;
        let mut changed = false;

        // Camera
        theme::section_title(ui, t.camera);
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
            let w = ui.available_width() - 48.0;
            egui::ComboBox::from_id_salt("camera_combo")
                .width(w)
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
            if theme::button(
                ui,
                "↻",
                &BtnStyle::ghost().width(40.0).font(font(16.0, W::Regular)),
            )
            .on_hover_text(t.refresh)
            .clicked()
            {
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
                changed = true;
            }
            self.input = i.clone();
            self.pipeline.use_input(i);
        }
        let status = self.shared.camera_status.lock().clone();
        let (ok, text, retry) = match &status {
            CameraStatus::Starting => (false, t.cam_starting.to_string(), false),
            CameraStatus::Live(_) => (
                true,
                format!(
                    "{} · {}×{} · {} fps",
                    t.cam_live,
                    self.config.output_width,
                    self.config.output_height,
                    self.config.output_fps
                ),
                false,
            ),
            CameraStatus::File(n) => (true, format!("{} · {n}", t.cam_file), false),
            CameraStatus::NoCamera => (false, t.cam_none.to_string(), true),
            CameraStatus::Busy(_) => (false, t.cam_busy.to_string(), true),
            CameraStatus::Disconnected(_) => (false, t.cam_disconnected.to_string(), true),
            CameraStatus::Error(e) => (false, format!("{}: {e}", t.cam_error), true),
        };
        ui.horizontal_wrapped(|ui| {
            let c = if ok {
                theme::accent()
            } else {
                theme::live_red_text()
            };
            let (r, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 3.5, c);
            ui.label(RichText::new(text).font(font(13.0, W::Regular)).color(c));
        });
        if retry && theme::button(ui, t.retry, &BtnStyle::ghost()).clicked() {
            self.cameras = crate::pipeline::capture::list_cameras();
            self.pipeline.retry_camera();
        }
        self.vcam_block(ui);
        ui.add_space(14.0);

        // Detectors & display
        theme::section_title(ui, t.detectors);
        ui.spacing_mut().item_spacing.y = 4.0;
        changed |= theme::toggle_row(
            ui,
            t.t_emo,
            t.t_emo_sub,
            &mut self.config.detection.emotions_enabled,
        );
        changed |= theme::toggle_row(
            ui,
            t.t_gest,
            t.t_gest_sub,
            &mut self.config.detection.gestures_enabled,
        );
        changed |= theme::toggle_row(
            ui,
            t.t_show_emo,
            t.t_show_emo_sub,
            &mut self.config.ui.show_emotion_on_video,
        );
        changed |= theme::toggle_row(
            ui,
            t.t_frames,
            t.t_frames_sub,
            &mut self.config.ui.show_frames,
        );
        if !self.config.detection.emotions_enabled && !self.config.detection.gestures_enabled {
            ui.label(
                RichText::new(t.det_off_hint)
                    .font(font(12.0, W::Regular))
                    .color(theme::TEXT_3),
            );
        }
        let det = self.shared.detection.load_full();
        for e in [&det.emotion_error, &det.gesture_error]
            .into_iter()
            .flatten()
        {
            ui.colored_label(
                theme::live_red_text(),
                format!("{}: {e}", t.det_loading_failed),
            );
        }
        ui.add_space(18.0);
        ui.spacing_mut().item_spacing.y = 8.0;

        // Sensitivity
        ui.horizontal(|ui| {
            theme::section_title(ui, t.sensitivity);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{:.0}%",
                        self.config.detection.min_confidence * 100.0
                    ))
                    .font(mono(13.0, true)),
                );
            });
        });
        let mut pct = self.config.detection.min_confidence * 100.0;
        let old_w = ui.spacing().slider_width;
        ui.spacing_mut().slider_width = ui.available_width();
        if ui
            .add(egui::Slider::new(&mut pct, 40.0..=95.0).show_value(false))
            .changed()
        {
            self.config.detection.min_confidence = pct / 100.0;
            changed = true;
        }
        ui.spacing_mut().slider_width = old_w;
        ui.label(
            RichText::new(t.sens_hint)
                .font(font(12.0, W::Regular))
                .color(theme::TEXT_3),
        );
        ui.add_space(14.0);

        let header = |s: &str| {
            RichText::new(s.to_uppercase())
                .font(font(12.0, W::SemiBold))
                .color(theme::TEXT_2)
        };

        // Meme appearance
        egui::CollapsingHeader::new(header(t.sec_look))
            .default_open(false)
            .show(ui, |ui| {
                let o = &mut self.config.overlay;
                ui.label(t.corner);
                egui::ComboBox::from_id_salt("overlay_corner")
                    .selected_text(corner_name(o.corner))
                    .show_ui(ui, |ui| {
                        for c in Corner::ALL {
                            changed |= ui
                                .selectable_value(&mut o.corner, c, corner_name(c))
                                .changed();
                        }
                    });
                changed |= labeled_slider(
                    ui,
                    t.size,
                    egui::Slider::new(&mut o.size_pct, 5.0..=80.0).integer(),
                )
                .changed();
                changed |= labeled_slider(
                    ui,
                    t.margin,
                    egui::Slider::new(&mut o.margin_pct, 0.0..=20.0).integer(),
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
                    .changed();
                ui.label(
                    RichText::new(t.mirror_hint)
                        .font(font(12.0, W::Regular))
                        .color(theme::TEXT_3),
                );
            });

        // Advanced
        let mut rebuild = false;
        egui::CollapsingHeader::new(header(t.sec_advanced))
            .default_open(false)
            .show(ui, |ui| {
                let d = &mut self.config.detection;
                changed |= labeled_slider(
                    ui,
                    t.switch_margin,
                    egui::Slider::new(&mut d.switch_margin, 0.0..=0.5),
                )
                .changed();
                changed |= labeled_slider(
                    ui,
                    t.min_display,
                    egui::Slider::new(&mut d.min_display_ms, 0..=5000).step_by(100.0),
                )
                .changed();
                changed |= labeled_slider(
                    ui,
                    t.gesture_hold,
                    egui::Slider::new(&mut d.gesture_hold_ms, 0..=2000).step_by(50.0),
                )
                .changed();
                changed |= labeled_slider(
                    ui,
                    t.no_face_hold,
                    egui::Slider::new(&mut d.no_face_hold_ms, 200..=10000).step_by(100.0),
                )
                .changed();
                changed |=
                    labeled_slider(ui, t.rate, egui::Slider::new(&mut d.rate_hz, 2..=15)).changed();
                changed |= labeled_slider(
                    ui,
                    t.smoothing,
                    egui::Slider::new(&mut d.smoothing_window, 1..=15),
                )
                .changed();
                changed |= labeled_slider(
                    ui,
                    t.analysis_width,
                    egui::Slider::new(&mut d.analysis_width, 160..=1280).step_by(32.0),
                )
                .changed();
                let res = (self.config.output_width, self.config.output_height);
                ui.label(t.resolution);
                egui::ComboBox::from_id_salt("output_resolution")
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
                changed |= labeled_slider(
                    ui,
                    t.output_fps_label,
                    egui::Slider::new(&mut self.config.output_fps, 10..=30),
                )
                .changed();
                if cfg!(any(windows, target_os = "macos")) {
                    changed |= ui
                        .checkbox(&mut self.config.global_hotkeys, t.global_hotkeys)
                        .changed();
                }
                ui.separator();
                ui.label(RichText::new(t.lib_limits).font(font(13.0, W::Medium)));
                let l = &mut self.config.library;
                changed |= labeled_slider(
                    ui,
                    t.max_import,
                    egui::Slider::new(&mut l.max_import_mb, 10..=1000),
                )
                .changed();
                changed |= labeled_slider(
                    ui,
                    t.clip_side,
                    egui::Slider::new(&mut l.max_clip_side_px, 160..=720).step_by(16.0),
                )
                .changed();
                changed |= labeled_slider(
                    ui,
                    t.clip_fps,
                    egui::Slider::new(&mut l.max_clip_fps, 5..=30),
                )
                .changed();
                changed |= labeled_slider(
                    ui,
                    t.clip_seconds,
                    egui::Slider::new(&mut l.max_clip_seconds, 2..=30),
                )
                .changed();
                rebuild = ui.button(t.rebuild_cache).clicked();
            });

        // Library
        let (mut restore, mut export, mut import, mut manage) = (false, false, false, false);
        egui::CollapsingHeader::new(header(t.sec_library))
            .default_open(false)
            .show(ui, |ui| {
                manage = ui.button(t.manage_memes).clicked();
                export = ui.button(t.export_lib).clicked();
                import = ui.button(t.import_lib).clicked();
                restore = ui.button(t.restore_defaults).clicked();
                if ui.button(t.open_data_dir).clicked() {
                    crate::platform::reveal_in_file_manager(&self.library.paths.library_json());
                }
                ui.label(
                    RichText::new(t.audio_hint)
                        .font(font(12.0, W::Regular))
                        .color(theme::TEXT_3),
                );
            });

        if changed {
            self.config_changed();
        }
        if rebuild {
            self.rebuild_all();
        }
        if manage {
            self.view = View::Library;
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

    fn vcam_block(&mut self, ui: &mut Ui) {
        let t = tr();
        let out = self.shared.virtual_cam.lock().clone();
        let (text, install) = match (&self.vcam, out) {
            (VirtualCamStatus::NotSupported, _) => (t.vcam_mac.to_string(), false),
            (VirtualCamStatus::Installed, VirtualCamOutput::Failed(e)) => {
                (format!("{} ({e})", t.vcam_failed), false)
            }
            (VirtualCamStatus::Installed, _) => (format!("{} {}", t.vcam_ok, t.vcam_hint), false),
            (VirtualCamStatus::NotInstalled, _) => (t.vcam_not_installed.to_string(), true),
            (VirtualCamStatus::DllMissing, _) => (t.vcam_dll_missing.to_string(), false),
        };
        egui::Frame::new()
            .fill(white_a(0.04))
            .corner_radius(9)
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(text)
                        .font(font(13.0, W::Regular))
                        .color(theme::TEXT_2),
                );
                if install
                    && theme::button(
                        ui,
                        t.vcam_install,
                        &BtnStyle::primary().pad(Vec2::new(14.0, 8.0)),
                    )
                    .clicked()
                {
                    match crate::platform::install_virtual_camera() {
                        Ok(()) => self.toast(t.vcam_install_started),
                        Err(e) => self.toast_err(format!("{e:#}")),
                    }
                }
            });
    }
}

/// Dashed "+" tile ("Додати" under the plus when the category is empty).
/// Slider with its label on a row above and the track filling the panel width,
/// so long labels never push the sidebar wider than the window.
fn labeled_slider(ui: &mut Ui, label: &str, slider: egui::Slider) -> egui::Response {
    ui.add_space(4.0);
    ui.label(
        RichText::new(label)
            .font(font(13.0, W::Regular))
            .color(theme::TEXT_2),
    );
    let old = ui.spacing().slider_width;
    // Leave room for the value box next to the track.
    ui.spacing_mut().slider_width = (ui.available_width() - 72.0).max(60.0);
    let r = ui.add(slider);
    ui.spacing_mut().slider_width = old;
    r
}

pub(super) fn add_tile(ui: &mut Ui, size: f32, with_label: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = resp.hovered();
    let col = if hovered {
        theme::accent()
    } else {
        white_a(0.16)
    };
    let fg = if hovered {
        theme::accent()
    } else {
        theme::TEXT_2
    };
    dashed_rect(ui.painter(), rect.shrink(0.75), 10.0, Stroke::new(1.5, col));
    if with_label {
        ui.painter().text(
            rect.center() - Vec2::new(0.0, 7.0),
            egui::Align2::CENTER_CENTER,
            "+",
            font(22.0, W::Regular),
            fg,
        );
        ui.painter().text(
            rect.center() + Vec2::new(0.0, 14.0),
            egui::Align2::CENTER_CENTER,
            tr().add_short,
            font(10.0, W::Medium),
            fg,
        );
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "+",
            font(22.0, W::Regular),
            fg,
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tr().add_meme)
}

/// Dashed rounded-rectangle outline.
pub(super) fn dashed_rect(p: &egui::Painter, rect: Rect, r: f32, stroke: Stroke) {
    let mut pts = Vec::new();
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -90.0f32),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), 90.0),
        (Pos2::new(rect.left() + r, rect.top() + r), 180.0),
    ];
    for (c, start) in corners {
        for i in 0..=6 {
            let a = (start + 15.0 * i as f32).to_radians();
            pts.push(c + Vec2::new(a.cos(), a.sin()) * r);
        }
    }
    pts.push(pts[0]);
    p.extend(egui::Shape::dashed_line(&pts, stroke, 5.0, 4.0));
}
