//! "New meme" dialog from the redesign: drop zone / file picker, caption,
//! and a single target emotion or gesture.

use std::path::PathBuf;

use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2};

use super::categories::{self, Category};
use super::sidebar::dashed_rect;
use super::theme::{self, font, white_a, BtnStyle, W};
use super::MemeCamApp;
use crate::i18n::tr;
use crate::memes::decode;
use crate::memes::model::Meme;

pub struct UploadState {
    /// None = manual only.
    pub target: Option<Category>,
    pub caption: String,
    pub file: Option<PathBuf>,
    preview: Option<TextureHandle>,
}

impl MemeCamApp {
    pub(super) fn open_upload(&mut self, target: Option<Category>) {
        self.upload = Some(UploadState {
            target: Some(target.unwrap_or(categories::ALL[0])),
            caption: String::new(),
            file: None,
            preview: None,
        });
    }

    /// While the dialog is open, a dropped file goes into it instead of straight to the library.
    pub(super) fn upload_takes_drop(&mut self, ctx: &egui::Context, files: &mut Vec<PathBuf>) {
        if let Some(st) = &mut self.upload {
            if let Some(p) = files.iter().find(|p| decode::is_supported(p)).cloned() {
                set_file(ctx, st, p);
                files.clear();
            }
        }
    }

    pub(super) fn upload_modal(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.upload.take() else {
            return;
        };
        let t = tr();
        let mut close = false;
        let mut save = false;
        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let resp = egui::Modal::new(egui::Id::unique("upload_modal"))
            .backdrop_color(theme::rgba(0, 0, 0, 0.6))
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_MODAL)
                    .corner_radius(16)
                    .stroke(Stroke::new(1.0, white_a(0.08))),
            )
            .show(ctx, |ui| {
                ui.set_width(540.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                // Header
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(20, 18))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(t.new_meme).font(font(17.0, W::SemiBold)));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let s = BtnStyle::ghost()
                                        .width(30.0)
                                        .height(30.0)
                                        .pad(Vec2::ZERO)
                                        .font(font(16.0, W::Regular));
                                    if theme::button(ui, "×", &s).clicked() {
                                        close = true;
                                    }
                                },
                            );
                        });
                    });
                divider(ui);
                egui::Frame::new().inner_margin(20.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 18.0;
                    // Drop zone
                    let (rect, zone) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 200.0),
                        Sense::click(),
                    );
                    let p = ui.painter();
                    let active = hovering_files || zone.hovered();
                    if active {
                        p.rect_filled(
                            rect,
                            CornerRadius::same(12),
                            theme::with_alpha(theme::accent(), 0.08),
                        );
                    }
                    dashed_rect(
                        p,
                        rect.shrink(0.75),
                        12.0,
                        Stroke::new(
                            1.5,
                            if active {
                                theme::accent()
                            } else {
                                white_a(0.18)
                            },
                        ),
                    );
                    match (&st.preview, &st.file) {
                        (Some(tex), _) => {
                            let [w, h] = tex.resolution();
                            let inner = rect.shrink(10.0);
                            let s = (inner.width() / w as f32).min(inner.height() / h as f32);
                            let r = Rect::from_center_size(
                                inner.center(),
                                Vec2::new(w as f32 * s, h as f32 * s),
                            );
                            p.image(
                                tex.id(),
                                r,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                        (None, Some(f)) => {
                            p.text(
                                rect.center() - Vec2::new(0.0, 12.0),
                                egui::Align2::CENTER_CENTER,
                                "🎬",
                                font(28.0, W::Regular),
                                theme::TEXT,
                            );
                            let name = f
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            p.text(
                                rect.center() + Vec2::new(0.0, 22.0),
                                egui::Align2::CENTER_CENTER,
                                name,
                                font(13.0, W::Regular),
                                theme::TEXT_2,
                            );
                        }
                        (None, None) => {
                            p.text(
                                rect.center() - Vec2::new(0.0, 11.0),
                                egui::Align2::CENTER_CENTER,
                                t.drop_title,
                                font(15.0, W::Medium),
                                theme::TEXT,
                            );
                            // "or choose a file · formats" with the link part in accent.
                            let mut job = egui::text::LayoutJob::default();
                            let fmt = |c: Color32| egui::TextFormat {
                                font_id: font(13.0, W::Regular),
                                color: c,
                                ..Default::default()
                            };
                            job.append(&format!("{} ", t.drop_or), 0.0, fmt(theme::TEXT_2));
                            job.append(t.choose_file, 0.0, fmt(theme::accent()));
                            job.append(&format!(" · {}", t.drop_formats), 0.0, fmt(theme::TEXT_2));
                            let g = ui.painter().layout_job(job);
                            p.galley(
                                rect.center() + Vec2::new(-g.size().x / 2.0, 6.0),
                                g,
                                theme::TEXT_2,
                            );
                        }
                    }
                    if zone.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if zone.clicked() {
                        let exts: Vec<&str> = decode::IMAGE_EXTS
                            .iter()
                            .chain(decode::VIDEO_EXTS.iter())
                            .copied()
                            .collect();
                        if let Some(f) = rfd::FileDialog::new()
                            .add_filter(t.file_filter_media, &exts)
                            .pick_file()
                        {
                            set_file(ui.ctx(), &mut st, f);
                        }
                    }
                    // Caption
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.label(
                            RichText::new(t.caption)
                                .font(font(13.0, W::Regular))
                                .color(theme::TEXT_2),
                        );
                        egui::Frame::new()
                            .fill(theme::BG_WINDOW)
                            .corner_radius(9)
                            .stroke(Stroke::new(1.0, white_a(0.1)))
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut st.caption)
                                        .hint_text(t.caption_ph)
                                        .frame(egui::Frame::NONE)
                                        .font(font(14.0, W::Regular))
                                        .desired_width(f32::INFINITY),
                                );
                            });
                    });
                    // Target chips
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.label(
                            RichText::new(t.target)
                                .font(font(13.0, W::Regular))
                                .color(theme::TEXT_2),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                            let mut options: Vec<Option<Category>> =
                                categories::ALL.iter().map(|c| Some(*c)).collect();
                            options.push(None);
                            for opt in options {
                                let active = st.target == opt;
                                let (label, dot) = match opt {
                                    Some(c) => (c.name(), theme::dot_color(c.hue())),
                                    None => (t.target_manual, theme::TEXT_3),
                                };
                                if chip(ui, label, dot, active).clicked() {
                                    st.target = opt;
                                }
                            }
                        });
                    });
                });
                divider(ui);
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(20, 16))
                    .show(ui, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let can = st.file.is_some();
                            let mut add = BtnStyle::primary().pad(Vec2::new(18.0, 10.0)).radius(9);
                            if !can {
                                add.fill = theme::with_alpha(theme::accent(), 0.4);
                                add.hover_fill = add.fill;
                            }
                            if theme::button(ui, t.add, &add).clicked() && can {
                                save = true;
                            }
                            if theme::button(
                                ui,
                                t.cancel,
                                &BtnStyle::outline(false).pad(Vec2::new(16.0, 10.0)),
                            )
                            .clicked()
                            {
                                close = true;
                            }
                        });
                    });
            });
        if resp.should_close() {
            close = true;
        }
        if save {
            self.save_upload(&st);
        } else if !close {
            self.upload = Some(st);
        }
    }

    fn save_upload(&mut self, st: &UploadState) {
        let Some(path) = st.file.clone() else { return };
        let name = if st.caption.trim().is_empty() {
            path.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        } else {
            st.caption.trim().to_string()
        };
        let template = Meme {
            name: name.clone(),
            triggers: st.target.map(|c| vec![c.trigger()]).unwrap_or_default(),
            ..Default::default()
        };
        let job = self.importer.add_file(path, Some(template), false);
        self.imports.insert(
            job,
            super::ImportProgress {
                name,
                fraction: 0.0,
                meme: None,
            },
        );
        if let Some(c) = st.target {
            self.pending_primary.insert(job, c);
            if c.is_emotion() {
                self.config.ui.emotions_collapsed = false;
            } else {
                self.config.ui.gestures_collapsed = false;
            }
        } else {
            self.config.ui.other_collapsed = false;
        }
        self.config.ui.settings_tab = false;
        self.config_changed();
    }
}

fn set_file(ctx: &egui::Context, st: &mut UploadState, path: PathBuf) {
    st.preview = None;
    if decode::kind_from_ext(&path) != Some(crate::memes::model::MemeKind::Video) {
        if let Ok(img) = decode::image_anim::decode_still(&path) {
            let (w, h) = crate::imgops::fit_within(img.width(), img.height(), 512);
            let small = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
            let ci =
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], small.as_raw());
            st.preview = Some(ctx.load_texture("upload-preview", ci, egui::TextureOptions::LINEAR));
        }
    }
    st.file = Some(path);
}

fn divider(ui: &mut egui::Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter()
        .hline(r.x_range(), r.top(), Stroke::new(1.0, white_a(0.06)));
}

fn chip(ui: &mut egui::Ui, label: &str, dot: Color32, active: bool) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font(13.0, W::Regular), theme::TEXT);
    let size = Vec2::new(g.size().x + 8.0 + 6.0 + 22.0, g.size().y + 14.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let (border, bg) = if active {
        (theme::accent(), theme::with_alpha(theme::accent(), 0.12))
    } else if resp.hovered() {
        (white_a(0.25), Color32::TRANSPARENT)
    } else {
        (white_a(0.10), Color32::TRANSPARENT)
    };
    p.rect(
        rect,
        CornerRadius::same(255),
        bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    p.circle_filled(
        Pos2::new(rect.left() + 11.0 + 4.0, rect.center().y),
        4.0,
        dot,
    );
    p.galley(
        Pos2::new(
            rect.left() + 11.0 + 8.0 + 6.0,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        theme::TEXT,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}
