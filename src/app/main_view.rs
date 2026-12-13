//! Main window from the redesign: title bar, camera preview with overlays,
//! and the control bar under it.

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use super::categories::{self, Category};
use super::theme::{self, font, mono, white_a, BtnStyle, W};
use super::MemeCamApp;
use crate::i18n::{self, tr, Lang};
use crate::pipeline::CameraStatus;
use crate::selector::ManualChoice;

/// Space left for the macOS traffic lights in the full-size-content title bar.
const TRAFFIC_LIGHTS_W: f32 = if cfg!(target_os = "macos") { 72.0 } else { 0.0 };

impl MemeCamApp {
    pub(super) fn titlebar(&mut self, ui: &mut Ui) {
        let t = tr();
        let rect = ui.max_rect();
        // Dragging the empty title bar moves the window (macOS full-size content view).
        let bg = ui.interact(
            rect,
            ui.scope_id().with("titlebar_drag"),
            Sense::click_and_drag(),
        );
        if bg.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if bg.double_clicked() {
            let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.add_space(TRAFFIC_LIGHTS_W);
            ui.label(egui::RichText::new("MemeCam").font(font(14.0, W::SemiBold)));
            // Camera status pill.
            let status = self.shared.camera_status.lock().clone();
            let (dot, label) = match &status {
                CameraStatus::Live(n) | CameraStatus::File(n) => (theme::accent(), n.clone()),
                CameraStatus::Starting => (theme::TEXT_3, t.cam_starting.to_string()),
                CameraStatus::NoCamera => (
                    theme::live_red(),
                    t.cam_none.split('.').next().unwrap_or("").to_string(),
                ),
                CameraStatus::Busy(_) | CameraStatus::Disconnected(_) | CameraStatus::Error(_) => {
                    (theme::live_red(), t.cam_error.to_string())
                }
            };
            theme::pill(
                ui,
                Some(dot),
                &label,
                theme::TEXT_2,
                white_a(0.05),
                font(13.0, W::Regular),
                Vec2::new(10.0, 5.0),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let key = if cfg!(target_os = "macos") {
                    "⌘M"
                } else {
                    "Ctrl+M"
                };
                if theme::button(ui, t.to_mini, &BtnStyle::ghost().hint(key, theme::TEXT_2))
                    .clicked()
                {
                    self.enter_mini();
                }
                self.lang_switch(ui);
            });
        });
    }

    fn lang_switch(&mut self, ui: &mut Ui) {
        let cur = i18n::lang();
        let frame = egui::Frame::new()
            .fill(white_a(0.06))
            .corner_radius(8)
            .inner_margin(2.0);
        frame
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                // Parent layout is right-to-left: add EN first so УКР ends up on the left.
                {
                    for (l, label) in [(Lang::En, "EN"), (Lang::Uk, "УКР")] {
                        let active = cur == l;
                        let style = BtnStyle {
                            fill: if active {
                                theme::TEXT
                            } else {
                                Color32::TRANSPARENT
                            },
                            hover_fill: if active { theme::TEXT } else { white_a(0.06) },
                            stroke: Stroke::NONE,
                            hover_stroke: Stroke::NONE,
                            fg: if active {
                                theme::ON_ACCENT
                            } else {
                                theme::TEXT_2
                            },
                            radius: 6,
                            pad: Vec2::new(9.0, 5.0),
                            font: mono(12.0, true),
                            hint: None,
                            min_width: 0.0,
                            height: None,
                        };
                        if theme::button(ui, label, &style).clicked() && !active {
                            self.set_language(l);
                        }
                    }
                }
            })
            .response
            .on_hover_text(tr().lang_title);
    }

    pub(super) fn set_language(&mut self, l: Lang) {
        i18n::set_lang(l);
        self.config.ui.lang = Some(l.code().to_owned());
        self.config_changed();
    }

    /// Preview area + control bar (central panel content).
    pub(super) fn main_area(&mut self, ui: &mut Ui) {
        let avail = ui.available_rect_before_wrap();
        let bar_h = 60.0;
        let preview_rect = Rect::from_min_max(
            avail.min,
            Pos2::new(avail.max.x, avail.max.y - bar_h - 12.0),
        );
        let bar_rect = Rect::from_min_max(Pos2::new(avail.min.x, avail.max.y - bar_h), avail.max);
        self.preview(ui, preview_rect);
        let mut bar_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        self.control_bar(&mut bar_ui, bar_rect);
        ui.allocate_rect(avail, Sense::hover());
    }

    fn preview(&mut self, ui: &mut Ui, rect: Rect) {
        let t = tr();
        let painter = ui.painter_at(rect);
        theme::stripes(&painter, rect, 12);
        // Fit the output frame (contain), so the meme in the corner is never cropped.
        let mut img_rect = rect;
        if let Some(tex) = &self.preview_tex {
            let [w, h] = self.preview_size;
            let aspect = w.max(1) as f32 / h.max(1) as f32;
            let mut size = Vec2::new(rect.width(), rect.width() / aspect);
            if size.y > rect.height() {
                size = Vec2::new(rect.height() * aspect, rect.height());
            }
            img_rect = Rect::from_center_size(rect.center(), size);
            theme::paint_cover(&painter, img_rect, tex, 12, Color32::WHITE);
        } else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "camera feed…",
                mono(13.0, false),
                theme::TEXT_DIM,
            );
        }

        if self.config.ui.show_frames {
            self.draw_detection(ui, img_rect);
        }

        // On-air pill (top-left).
        let on_air = self.shared.on_air.lock().clone();
        let air_name = on_air
            .meme
            .and_then(|id| self.library.get(id))
            .map(|m| m.name.clone());
        let label = match air_name {
            Some(n) => format!("{}: {n}", t.live),
            None => format!("{}: {}", t.live, t.no_meme_lower),
        };
        let galley = ui
            .painter()
            .layout_no_wrap(label, font(13.0, W::Medium), theme::TEXT);
        let pad = Vec2::new(12.0, 8.0);
        let pill_rect = Rect::from_min_size(
            img_rect.min + Vec2::splat(16.0),
            Vec2::new(
                galley.size().x + 15.0 + pad.x * 2.0,
                galley.size().y + pad.y * 2.0,
            ),
        );
        theme::paint_pill(
            &painter,
            pill_rect,
            Some(theme::live_red()),
            galley,
            theme::rgba(10, 10, 11, 0.72),
            pad,
        );

        // "Detected" card (top-right), only with "Emotion on video".
        if self.config.ui.show_emotion_on_video {
            let det = self.shared.detection.load_full();
            if let Some((cat, conf)) = categories::detected(&det) {
                let w = 220.0;
                let card = Rect::from_min_size(
                    Pos2::new(img_rect.right() - 16.0 - w, img_rect.top() + 16.0),
                    Vec2::new(w, 76.0),
                );
                painter.rect_filled(card, CornerRadius::same(12), theme::rgba(10, 10, 11, 0.72));
                let x = card.left() + 14.0;
                painter.text(
                    Pos2::new(x, card.top() + 12.0),
                    Align2::LEFT_TOP,
                    t.detected.to_uppercase(),
                    font(11.0, W::Medium),
                    theme::TEXT_2,
                );
                let color = theme::dot_color(cat.hue());
                let y = card.top() + 40.0;
                painter.circle_filled(Pos2::new(x + 5.0, y), 5.0, color);
                painter.text(
                    Pos2::new(x + 18.0, y),
                    Align2::LEFT_CENTER,
                    cat.name(),
                    font(16.0, W::SemiBold),
                    theme::TEXT,
                );
                painter.text(
                    Pos2::new(card.right() - 14.0, y),
                    Align2::RIGHT_CENTER,
                    format!("{:.0}%", conf * 100.0),
                    mono(13.0, true),
                    theme::TEXT_2,
                );
                let track = Rect::from_min_size(
                    Pos2::new(x, card.bottom() - 16.0),
                    Vec2::new(w - 28.0, 4.0),
                );
                painter.rect_filled(track, CornerRadius::same(2), white_a(0.1));
                let anim =
                    ui.ctx()
                        .animate_value_with_time(ui.scope_id().with("conf_bar"), conf, 0.4);
                painter.rect_filled(
                    Rect::from_min_size(
                        track.min,
                        Vec2::new(track.width() * anim.clamp(0.0, 1.0), 4.0),
                    ),
                    CornerRadius::same(2),
                    color,
                );
            }
        }

        // Toasts (bottom-centre of the preview).
        let mut y = rect.bottom() - 16.0;
        for toast in self.toasts.iter().rev().take(3) {
            let color = if toast.level == super::Level::Error {
                Color32::from_rgb(255, 140, 130)
            } else {
                theme::TEXT
            };
            let g = ui.painter().layout(
                toast.text.clone(),
                font(13.0, W::Regular),
                color,
                rect.width() - 80.0,
            );
            let r = Rect::from_min_size(
                Pos2::new(
                    rect.center().x - g.size().x / 2.0 - 12.0,
                    y - g.size().y - 16.0,
                ),
                g.size() + Vec2::new(24.0, 16.0),
            );
            painter.rect_filled(r, CornerRadius::same(10), theme::rgba(10, 10, 11, 0.8));
            painter.galley(r.min + Vec2::new(12.0, 8.0), g, color);
            y = r.top() - 8.0;
        }
    }

    /// Face box (with "Joy 92%" label when "Emotion on video" is on) and hand skeletons.
    fn draw_detection(&self, ui: &Ui, rect: Rect) {
        let det = self.shared.detection.load_full();
        let Some(cam) = self.shared.latest.load_full() else {
            return;
        };
        let (cw, ch) = (cam.frame.width, cam.frame.height);
        let (ow, oh) = (self.config.output_width, self.config.output_height);
        let (cx, cy, crw, crh) = crate::imgops::cover_crop(cw, ch, ow, oh);
        let mirror = self.config.mirror_output;
        let map = |x: f32, y: f32| -> Pos2 {
            let mut u = (x - cx as f32) / crw as f32;
            let v = (y - cy as f32) / crh as f32;
            if mirror {
                u = 1.0 - u;
            }
            Pos2::new(
                rect.left() + u * rect.width(),
                rect.top() + v * rect.height(),
            )
        };
        let painter = ui.painter_at(rect);
        let acc = theme::accent();
        if let Some(f) = det.face {
            let a = map(f.x, f.y);
            let b = map(f.x + f.w, f.y + f.h);
            let r = Rect::from_two_pos(a, b);
            painter.rect_stroke(
                r,
                CornerRadius::same(14),
                Stroke::new(2.0, acc),
                StrokeKind::Outside,
            );
            if self.config.ui.show_emotion_on_video {
                if let Some((e, c)) = det.emotion {
                    let text = format!("{} {:.0}%", Category::Emotion(e).name(), c * 100.0);
                    let g = ui
                        .painter()
                        .layout_no_wrap(text, mono(12.0, true), theme::ON_ACCENT);
                    let lr = Rect::from_min_size(
                        Pos2::new(r.left() - 2.0, r.top() - 28.0),
                        g.size() + Vec2::new(16.0, 6.0),
                    );
                    painter.rect_filled(lr, CornerRadius::same(6), acc);
                    painter.galley(lr.min + Vec2::new(8.0, 3.0), g, theme::ON_ACCENT);
                }
            }
        }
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
        for lm in &det.hand_landmarks {
            for (a, b) in BONES {
                if let (Some(pa), Some(pb)) = (lm.get(a), lm.get(b)) {
                    painter.line_segment(
                        [map(pa[0], pa[1]), map(pb[0], pb[1])],
                        Stroke::new(2.0, acc),
                    );
                }
            }
        }
    }

    fn control_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let t = tr();
        ui.painter().rect(
            rect,
            CornerRadius::same(12),
            theme::BG_PANEL,
            Stroke::new(1.0, white_a(0.06)),
            StrokeKind::Inside,
        );
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.x = 14.0;
        let manual = self.manual();
        let auto = manual == ManualChoice::Auto;
        // Auto / Manual segment.
        egui::Frame::new()
            .fill(theme::BG_DARK)
            .corner_radius(10)
            .inner_margin(3.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let seg = |active: bool, manual_style: bool| {
                    let (fill, fg) = match (active, manual_style) {
                        (true, false) => (theme::accent(), theme::ON_ACCENT),
                        (true, true) => (theme::TEXT, theme::ON_ACCENT),
                        _ => (Color32::TRANSPARENT, theme::TEXT),
                    };
                    BtnStyle {
                        fill,
                        hover_fill: if active { fill } else { white_a(0.06) },
                        stroke: Stroke::NONE,
                        hover_stroke: Stroke::NONE,
                        fg,
                        radius: 8,
                        pad: Vec2::new(14.0, 8.0),
                        font: font(14.0, W::Medium),
                        hint: None,
                        min_width: 0.0,
                        height: None,
                    }
                    .hint("", fg)
                };
                let a = seg(auto, false).hint(
                    "A",
                    theme::with_alpha(if auto { theme::ON_ACCENT } else { theme::TEXT }, 0.6),
                );
                if theme::button(ui, t.mode_auto, &a).clicked() {
                    self.set_auto();
                }
                let m = seg(!auto, true).hint(
                    "M",
                    theme::with_alpha(if !auto { theme::ON_ACCENT } else { theme::TEXT }, 0.6),
                );
                if theme::button(ui, t.mode_manual, &m).clicked() {
                    self.set_manual_mode();
                }
            });
        let hint = if auto { t.hint_auto } else { t.hint_manual };
        let hint_w = 300.0_f32.min(ui.available_width() * 0.4);
        ui.allocate_ui_with_layout(
            Vec2::new(hint_w, 40.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(hint_w);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(hint)
                            .font(font(13.0, W::Regular))
                            .color(theme::TEXT_2),
                    )
                    .wrap(),
                );
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.x = 14.0;
            let none_active = manual == ManualChoice::NoMeme;
            if theme::button(
                ui,
                t.no_meme,
                &BtnStyle::outline(none_active).hint("0", theme::TEXT_2),
            )
            .clicked()
            {
                self.set_no_meme();
            }
            let s = self.shared.stats.view();
            let hz = if i18n::lang() == Lang::Uk {
                "Гц"
            } else {
                "Hz"
            };
            let mb = if i18n::lang() == Lang::Uk {
                "МБ"
            } else {
                "MB"
            };
            let stats = format!(
                "{:.0} fps · {:.1} {hz} · CPU {:.0}% · {:.0} {mb}",
                s.out_fps, s.det_fps, s.cpu_pct, s.mem_mb
            );
            ui.label(
                egui::RichText::new(stats)
                    .font(mono(12.0, false))
                    .color(theme::TEXT_MONO),
            );
        });
    }
}
