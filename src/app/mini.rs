//! Floating mini menu: a separate always-on-top, frameless, draggable window
//! shown while the main window is hidden. Lets the user pick memes without
//! opening the app (e.g. while Meet is in front).

use std::time::{Duration, Instant};

use egui::{
    Color32, ColorImage, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2, ViewportId,
};
use fast_image_resize::Resizer;

use super::categories::{self, Category};
use super::theme::{self, font, mono, white_a, BtnStyle, W};
use super::MemeCamApp;
use crate::i18n::tr;
use crate::selector::ManualChoice;

pub const WIDTH: f32 = 380.0;
const ROW_H: f32 = 60.0;
const PAD: f32 = 12.0;
const COLS: usize = 4;
const GAP: f32 = 8.0;

#[derive(Default)]
pub struct MiniState {
    cam_tex: Option<TextureHandle>,
    cam_at: Option<Instant>,
    /// Hidden-root bookkeeping: the root was hidden by us.
    root_hidden: bool,
}

fn tile_w() -> f32 {
    (WIDTH - PAD * 2.0 - GAP * (COLS as f32 - 1.0)) / COLS as f32
}

fn tile_h() -> f32 {
    // padding 6 + square image + gap 6 + label 14 + padding 6
    6.0 + (tile_w() - 12.0) + 6.0 + 14.0 + 6.0
}

pub fn height(expanded: bool) -> f32 {
    if !expanded {
        return ROW_H;
    }
    let rows = categories::ALL.len().div_ceil(COLS) as f32;
    ROW_H + 1.0 + PAD + rows * tile_h() + (rows - 1.0) * GAP + 10.0 + 38.0 + PAD
}

pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("memecam_mini_menu")
}

impl MiniState {
    /// The main window is visible again (e.g. shown via the OS); forget that we hid it.
    pub fn reset_root(&mut self) {
        self.root_hidden = false;
    }
}

impl MemeCamApp {
    pub(super) fn enter_mini(&mut self) {
        self.mini_mode = true;
    }

    pub(super) fn exit_mini(&mut self, ctx: &egui::Context) {
        self.mini_mode = false;
        self.mini.root_hidden = false;
        ctx.send_viewport_cmd_to(ViewportId::ROOT, egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd_to(ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(ViewportId::ROOT, egui::ViewportCommand::Focus);
    }

    /// Called every frame from the root `ui` while in mini mode.
    pub(super) fn mini_window(&mut self, ctx: &egui::Context) {
        if !self.mini.root_hidden {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, egui::ViewportCommand::Visible(false));
            self.mini.root_hidden = true;
        }
        // Keep `ui` running while the root window is hidden (the mini window is drawn from it).
        ctx.send_viewport_cmd_to(
            ViewportId::ROOT,
            egui::ViewportCommand::RequestPaintWhileHidden,
        );
        ctx.request_repaint_after(Duration::from_millis(200));

        let expanded = self.config.ui.mini_expanded;
        let pos = self
            .config
            .ui
            .mini_pos
            .map(|p| Pos2::new(p[0], p[1]))
            .unwrap_or_else(|| {
                let mon = ctx
                    .input(|i| i.viewport().monitor_size)
                    .unwrap_or(Vec2::new(1440.0, 900.0));
                Pos2::new(mon.x - WIDTH - 24.0, 64.0)
            });
        let builder = egui::ViewportBuilder::default()
            .with_title("MemeCam")
            .with_inner_size([WIDTH, height(expanded)])
            .with_position(pos)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_has_shadow(true);
        ctx.show_viewport_immediate(viewport_id(), builder, |ui, class| {
            let _ = class;
            self.mini_ui(ui, true);
        });
    }

    /// `real` = drawn in its own window (false: dev preview embedded in the main window).
    pub(super) fn mini_ui(&mut self, ui: &mut Ui, real: bool) {
        let ctx = ui.ctx().clone();
        if real {
            if ctx.input(|i| i.viewport().close_requested()) {
                self.exit_mini(&ctx);
                return;
            }
            self.handle_hotkeys(&ctx);
            self.remember_mini_position(&ctx);
        }
        self.update_mini_cam(&ctx);

        let t = tr();
        let full = ui.max_rect();
        let p = ui.painter();
        p.rect(
            full.shrink(0.5),
            CornerRadius::same(18),
            theme::rgba(30, 31, 33, 0.96),
            Stroke::new(1.0, white_a(0.09)),
            StrokeKind::Inside,
        );

        // --- Top row
        let row = Rect::from_min_size(full.min, Vec2::new(full.width(), ROW_H));
        let mut row_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row.shrink2(Vec2::new(8.0, 10.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row_ui.spacing_mut().item_spacing.x = 10.0;
        // Drag handle ⋮⋮
        let (hr, handle) =
            row_ui.allocate_exact_size(Vec2::new(14.0, 40.0), Sense::click_and_drag());
        // Grip: two columns of three dots.
        for dx in [-2.5f32, 2.5] {
            for dy in [-5.0f32, 0.0, 5.0] {
                row_ui.painter().circle_filled(
                    hr.center() + Vec2::new(dx, dy),
                    1.3,
                    theme::TEXT_DIM,
                );
            }
        }
        if handle.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
        if handle.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let _ = handle.on_hover_text(t.drag);
        // Round camera preview with a live dot.
        let (cr, _) = row_ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
        match &self.mini.cam_tex {
            Some(tex) => theme::paint_cover(row_ui.painter(), cr, tex, 20, Color32::WHITE),
            None => {
                row_ui.painter().circle_filled(
                    cr.center(),
                    20.0,
                    Color32::from_rgb(0x2A, 0x2B, 0x2E),
                );
            }
        }
        row_ui
            .painter()
            .circle_filled(cr.right_bottom() - Vec2::splat(5.0), 6.0, theme::BG_MODAL);
        row_ui.painter().circle_filled(
            cr.right_bottom() - Vec2::splat(5.0),
            4.0,
            theme::live_red(),
        );

        // Detected emotion + status (takes the remaining space).
        let det = self.shared.detection.load_full();
        let detected = categories::detected(&det);
        let on_air = self.shared.on_air.lock().clone();
        let meme = on_air.meme.and_then(|id| self.library.get(id)).cloned();
        let manual = self.manual();
        let mode = if manual == ManualChoice::Auto {
            t.mode_auto
        } else {
            t.mode_manual
        };
        let status = format!(
            "{mode} · {}",
            meme.as_ref()
                .map(|m| m.name.as_str())
                .unwrap_or(t.no_meme_lower)
        );
        let text_w = row_ui.available_width() - (40.0 + 36.0 + 36.0 + 30.0);
        row_ui.allocate_ui_with_layout(
            Vec2::new(text_w, 40.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    match detected {
                        Some((c, conf)) => {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter()
                                .circle_filled(r.center(), 4.0, theme::dot_color(c.hue()));
                            ui.label(egui::RichText::new(c.name()).font(font(14.0, W::SemiBold)));
                            ui.label(
                                egui::RichText::new(format!("{:.0}%", conf * 100.0))
                                    .font(mono(12.0, false))
                                    .color(theme::TEXT_2),
                            );
                        }
                        None => {
                            ui.label(
                                egui::RichText::new("—")
                                    .font(font(14.0, W::SemiBold))
                                    .color(theme::TEXT_2),
                            );
                        }
                    }
                });
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(status)
                            .font(font(12.0, W::Regular))
                            .color(theme::TEXT_2),
                    )
                    .truncate(),
                );
            },
        );
        // Current meme thumbnail (∅ when none).
        match &meme {
            Some(m) => {
                let hue = categories::of_meme(m).first().and_then(|c| c.hue());
                let m = m.clone();
                let resp = self.thumb(&mut row_ui, &m, 40.0, None, hue);
                if resp.clicked() {
                    self.set_no_meme();
                }
            }
            None => {
                let (r, _) = row_ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                row_ui
                    .painter()
                    .rect_filled(r, CornerRadius::same(9), white_a(0.05));
                row_ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    "∅",
                    font(16.0, W::Regular),
                    theme::TEXT_3,
                );
            }
        }
        // ▾ expand/collapse
        let (br, b) = row_ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
        row_ui.painter().rect_filled(
            br,
            CornerRadius::same(9),
            if b.hovered() {
                white_a(0.13)
            } else {
                white_a(0.07)
            },
        );
        let rot = ctx.animate_bool_with_time(b.id, self.config.ui.mini_expanded, 0.2)
            * std::f32::consts::PI;
        let c = br.center();
        let pts = [
            Vec2::new(-4.5, -2.0),
            Vec2::new(4.5, -2.0),
            Vec2::new(0.0, 3.0),
        ]
        .map(|v| {
            c + Vec2::new(
                v.x * rot.cos() - v.y * rot.sin(),
                v.x * rot.sin() + v.y * rot.cos(),
            )
        });
        row_ui.painter().add(egui::Shape::convex_polygon(
            pts.to_vec(),
            theme::TEXT,
            Stroke::NONE,
        ));
        if b.on_hover_text(if self.config.ui.mini_expanded {
            t.collapse
        } else {
            t.expand
        })
        .clicked()
        {
            self.config.ui.mini_expanded = !self.config.ui.mini_expanded;
            self.config_changed();
        }
        // ⤢ open the main window
        let (or, o) = row_ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
        row_ui.painter().rect_filled(
            or,
            CornerRadius::same(9),
            if o.hovered() {
                white_a(0.13)
            } else {
                white_a(0.07)
            },
        );
        // ⤢: diagonal double arrow.
        {
            let p = row_ui.painter();
            let st = Stroke::new(1.5, theme::TEXT);
            let (a, b) = (
                or.center() + Vec2::new(-5.0, 5.0),
                or.center() + Vec2::new(5.0, -5.0),
            );
            p.line_segment([a, b], st);
            p.line_segment([b, b + Vec2::new(-4.5, 0.0)], st);
            p.line_segment([b, b + Vec2::new(0.0, 4.5)], st);
            p.line_segment([a, a + Vec2::new(4.5, 0.0)], st);
            p.line_segment([a, a + Vec2::new(0.0, -4.5)], st);
        }
        if o.on_hover_text(t.open_app).clicked() {
            self.exit_mini(&ctx);
            return;
        }

        if !self.config.ui.mini_expanded {
            return;
        }

        // --- Expanded: quick-pick grid
        let top = full.top() + ROW_H;
        ui.painter().hline(
            full.x_range().shrink(1.0),
            top,
            Stroke::new(1.0, white_a(0.07)),
        );
        let area = Rect::from_min_max(
            Pos2::new(full.left() + PAD, top + 1.0 + PAD),
            Pos2::new(full.right() - PAD, full.bottom() - PAD),
        );
        let mut gui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        gui.spacing_mut().item_spacing = Vec2::splat(GAP);
        let auto = manual == ManualChoice::Auto;
        let air_cat = self.air_category();
        let mut clicked: Option<Category> = None;
        for row in categories::ALL.chunks(COLS) {
            gui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for &c in row {
                    let active_manual = !auto && air_cat == Some(c);
                    let active_auto = auto && detected.map(|(d, _)| d == c).unwrap_or(false);
                    if self.mini_tile(ui, c, active_manual, active_auto).clicked() {
                        clicked = Some(c);
                    }
                }
            });
        }
        gui.add_space(2.0);
        gui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let half = (area.width() - GAP) / 2.0;
            let none = BtnStyle::outline(manual == ManualChoice::NoMeme)
                .width(half)
                .height(38.0)
                .radius(10)
                .font(font(13.0, W::Regular))
                .hint("0", theme::TEXT_2);
            if theme::button(ui, t.no_meme, &none).clicked() {
                self.set_no_meme();
            }
            let a = BtnStyle {
                fill: if auto { theme::accent() } else { white_a(0.07) },
                hover_fill: if auto {
                    theme::accent_hover()
                } else {
                    white_a(0.12)
                },
                fg: if auto { theme::ON_ACCENT } else { theme::TEXT },
                ..BtnStyle::ghost()
            }
            .width(half)
            .height(38.0)
            .radius(10)
            .font(font(13.0, W::Medium))
            .hint(
                "A",
                theme::with_alpha(if auto { theme::ON_ACCENT } else { theme::TEXT }, 0.6),
            );
            if theme::button(ui, t.mode_auto, &a).clicked() {
                self.set_auto();
            }
        });
        if let Some(c) = clicked {
            if self.memes_of(c).is_empty() {
                self.exit_mini(&ctx);
                self.open_upload(Some(c));
            } else {
                self.pick_category(c);
            }
        }
    }

    fn mini_tile(
        &mut self,
        ui: &mut Ui,
        c: Category,
        active_manual: bool,
        active_auto: bool,
    ) -> egui::Response {
        let size = Vec2::new(tile_w(), tile_h());
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let hovered = resp.hovered();
        let p = ui.painter().clone();
        p.rect_filled(
            rect,
            CornerRadius::same(11),
            if hovered {
                white_a(0.07)
            } else {
                white_a(0.03)
            },
        );
        if active_manual {
            p.rect_stroke(
                rect,
                CornerRadius::same(11),
                Stroke::new(1.5, theme::live_red()),
                StrokeKind::Inside,
            );
        } else if active_auto {
            p.rect_stroke(
                rect,
                CornerRadius::same(11),
                Stroke::new(1.5, theme::accent()),
                StrokeKind::Inside,
            );
        }
        let img = Rect::from_min_size(
            rect.min + Vec2::splat(6.0),
            Vec2::splat(rect.width() - 12.0),
        );
        p.rect_filled(img, CornerRadius::same(8), theme::tone(c.hue()));
        let primary = self
            .primary_of(c)
            .and_then(|id| self.library.get(id).cloned());
        match primary {
            Some(m) => {
                let ctx = ui.ctx().clone();
                if let Some(tex) = self.thumbs.get(&ctx, m.id, &self.library.paths.thumb(m.id)) {
                    theme::paint_cover(&p, img, &tex, 8, Color32::WHITE);
                }
            }
            None => {
                p.text(
                    img.center(),
                    egui::Align2::CENTER_CENTER,
                    "+",
                    font(18.0, W::Regular),
                    theme::TEXT_3,
                );
            }
        }
        if let Some(k) = c.key() {
            let g = p.layout_no_wrap(k.to_string(), mono(10.0, true), theme::MEME_TEXT);
            let kr = Rect::from_min_size(
                Pos2::new(img.right() - 4.0 - g.size().x - 8.0, img.top() + 4.0),
                g.size() + Vec2::new(8.0, 0.0),
            );
            p.rect_filled(kr, CornerRadius::same(4), white_a(0.6));
            p.galley(kr.min + Vec2::new(4.0, 0.0), g, theme::MEME_TEXT);
        }
        let label_y = img.bottom() + 6.0 + 7.0;
        let g = p.layout_no_wrap(c.name().to_owned(), font(11.0, W::Regular), theme::TEXT);
        let clip = p.with_clip_rect(Rect::from_min_max(
            Pos2::new(rect.left() + 3.0, rect.top()),
            Pos2::new(rect.right() - 3.0, rect.bottom()),
        ));
        clip.galley(
            Pos2::new(
                rect.center().x - g.size().x.min(rect.width() - 6.0) / 2.0,
                label_y - g.size().y / 2.0,
            ),
            g,
            theme::TEXT,
        );
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.on_hover_text(c.name())
    }

    fn remember_mini_position(&mut self, ctx: &egui::Context) {
        let dragging = ctx.input(|i| i.pointer.any_down());
        if dragging {
            return;
        }
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            let cur = [r.min.x, r.min.y];
            let changed = self
                .config
                .ui
                .mini_pos
                .map(|p| (p[0] - cur[0]).abs() > 1.0 || (p[1] - cur[1]).abs() > 1.0)
                .unwrap_or(true);
            if changed {
                self.config.ui.mini_pos = Some(cur);
                self.config_changed();
            }
        }
    }

    /// Small camera snapshot for the round preview (≈5 fps, cheap).
    fn update_mini_cam(&mut self, ctx: &egui::Context) {
        let due = self
            .mini
            .cam_at
            .map(|t| t.elapsed() >= Duration::from_millis(200))
            .unwrap_or(true);
        if !due {
            return;
        }
        self.mini.cam_at = Some(Instant::now());
        let Some(cam) = self.shared.latest.load_full() else {
            return;
        };
        let f = &cam.frame;
        if f.width == 0 || f.height == 0 {
            return;
        }
        let side = 80u32;
        let crop = crate::imgops::cover_crop(f.width, f.height, side, side);
        let mut buf = vec![0u8; (side * side * 3) as usize];
        if crate::imgops::resize(
            &mut Resizer::new(),
            &f.data,
            f.width,
            f.height,
            &mut buf,
            side,
            side,
            3,
            Some(crop),
            true,
        )
        .is_err()
        {
            return;
        }
        if self.config.mirror_output {
            let mut f = crate::frame::RgbFrame {
                width: side,
                height: side,
                data: buf,
            };
            f.mirror();
            buf = f.data;
        }
        let img = ColorImage::from_rgb([side as usize, side as usize], &buf);
        match &mut self.mini.cam_tex {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => {
                self.mini.cam_tex = Some(ctx.load_texture("mini-cam", img, TextureOptions::LINEAR))
            }
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}
