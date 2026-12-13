//! Meme library panel: list with filters/search/bulk actions + per-meme editor.

use std::collections::HashSet;

use egui::{Color32, Key, RichText, Sense, Vec2};
use uuid::Uuid;

use super::{hotkey_string, MemeCamApp};
use crate::config::Corner;
use crate::detect::{Emotion, Gesture};
use crate::i18n::{corner_name, emotion_name, gesture_name, tr};
use crate::memes::model::{
    ChromaKey, Meme, MemeKind, OverlayOverride, Playback, Trigger, VideoOptions,
};
use crate::pipeline::compositor::placement;
use crate::selector::trigger_active;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Emotion(Emotion),
    Gesture(Gesture),
    Manual,
    Disabled,
    Errors,
}

#[derive(Default)]
pub struct LibraryUi {
    pub selected: Option<Uuid>,
    pub multi: HashSet<Uuid>,
    filter: Filter,
    search: String,
    pub capturing_hotkey: bool,
    hotkey_error: Option<String>,
    video_draft: Option<(Uuid, VideoOptions)>,
    confirm_delete: Option<Vec<Uuid>>,
    bulk_trigger: Option<Trigger>,
}

fn default_trigger() -> Trigger {
    Trigger::Emotion {
        emotion: Emotion::Happy,
        min_confidence: 0.6,
    }
}

fn matches_filter(m: &Meme, f: Filter, broken: bool) -> bool {
    match f {
        Filter::All => true,
        Filter::Emotion(e) => m.triggers.iter().any(|t| matches!(t, Trigger::Emotion { emotion, .. } | Trigger::Combo { emotion, .. } if *emotion == e)),
        Filter::Gesture(g) => m.triggers.iter().any(|t| matches!(t, Trigger::Gesture { gesture } | Trigger::Combo { gesture, .. } if *gesture == g)),
        Filter::Manual => m.triggers.is_empty(),
        Filter::Disabled => !m.enabled,
        Filter::Errors => broken,
    }
}

fn filter_label(f: Filter) -> String {
    let t = tr();
    match f {
        Filter::All => t.filter_all.into(),
        Filter::Emotion(e) => format!("{}: {} {}", t.filter_emotion, e.icon(), emotion_name(e)),
        Filter::Gesture(g) => format!("{}: {} {}", t.filter_gesture, g.icon(), gesture_name(g)),
        Filter::Manual => t.filter_manual.into(),
        Filter::Disabled => t.filter_disabled.into(),
        Filter::Errors => t.filter_errors.into(),
    }
}

/// Editor widget for one trigger. Returns true if changed.
fn trigger_editor<S: std::hash::Hash + std::fmt::Debug + Copy>(
    ui: &mut egui::Ui,
    id: S,
    t: &mut Trigger,
) -> bool {
    let tt = tr();
    let mut changed = false;
    let kind = match t {
        Trigger::Emotion { .. } => 0,
        Trigger::Gesture { .. } => 1,
        Trigger::Combo { .. } => 2,
        Trigger::NoFace => 3,
    };
    let mut new_kind = kind;
    egui::ComboBox::from_id_salt((id, "kind"))
        .width(110.0)
        .selected_text(match kind {
            0 => tt.trig_emotion,
            1 => tt.trig_gesture,
            2 => tt.trig_combo,
            _ => tt.trig_noface,
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut new_kind, 0, tt.trig_emotion);
            ui.selectable_value(&mut new_kind, 1, tt.trig_gesture);
            ui.selectable_value(&mut new_kind, 2, tt.trig_combo);
            ui.selectable_value(&mut new_kind, 3, tt.trig_noface);
        });
    if new_kind != kind {
        *t = match new_kind {
            0 => Trigger::Emotion {
                emotion: Emotion::Happy,
                min_confidence: 0.6,
            },
            1 => Trigger::Gesture {
                gesture: Gesture::ThumbsUp,
            },
            2 => Trigger::Combo {
                emotion: Emotion::Happy,
                min_confidence: 0.5,
                gesture: Gesture::ThumbsUp,
            },
            _ => Trigger::NoFace,
        };
        changed = true;
    }
    let emotion_combo = |ui: &mut egui::Ui, e: &mut Emotion| -> bool {
        let mut c = false;
        egui::ComboBox::from_id_salt((id, "emo"))
            .width(120.0)
            .selected_text(format!("{} {}", e.icon(), emotion_name(*e)))
            .show_ui(ui, |ui| {
                for x in Emotion::ALL {
                    c |= ui
                        .selectable_value(e, x, format!("{} {}", x.icon(), emotion_name(x)))
                        .changed();
                }
            });
        c
    };
    let gesture_combo = |ui: &mut egui::Ui, g: &mut Gesture| -> bool {
        let mut c = false;
        egui::ComboBox::from_id_salt((id, "ges"))
            .width(130.0)
            .selected_text(format!("{} {}", g.icon(), gesture_name(*g)))
            .show_ui(ui, |ui| {
                for x in Gesture::ALL {
                    c |= ui
                        .selectable_value(g, x, format!("{} {}", x.icon(), gesture_name(x)))
                        .changed();
                }
            });
        c
    };
    match t {
        Trigger::Emotion {
            emotion,
            min_confidence,
        } => {
            changed |= emotion_combo(ui, emotion);
            changed |= ui
                .add(egui::Slider::new(min_confidence, 0.1..=0.99).text(tt.trig_min_conf))
                .changed();
        }
        Trigger::Gesture { gesture } => {
            changed |= gesture_combo(ui, gesture);
        }
        Trigger::Combo {
            emotion,
            min_confidence,
            gesture,
        } => {
            changed |= emotion_combo(ui, emotion);
            changed |= gesture_combo(ui, gesture);
            changed |= ui
                .add(egui::Slider::new(min_confidence, 0.1..=0.99).text(tt.trig_min_conf))
                .changed();
        }
        Trigger::NoFace => {}
    }
    changed
}

impl MemeCamApp {
    /// Apply an edited meme without blocking: memory + pipeline now, disk via `touch`.
    fn commit_meme(&mut self, m: Meme) {
        if let Some(slot) = self.library.get_mut(m.id) {
            *slot = m;
        }
        self.library.touch();
        self.publish_library();
    }

    pub(super) fn library_ui(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        ui.horizontal(|ui| {
            if ui.button(t.back_to_preview).clicked() {
                self.view = super::View::Main;
            }
            if ui.button(t.add_meme).clicked() {
                self.pick_and_add_files();
            }
            ui.label(RichText::new(t.drop_hint).weak());
        });
        ui.separator();
        let avail = ui.available_size();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(avail.x * 0.42, avail.y),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    self.list_ui(ui);
                },
            );
            ui.separator();
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), avail.y),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("editor_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.editor_ui(ui);
                        });
                },
            );
        });
    }

    fn list_ui(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("lib_filter")
                .width(170.0)
                .selected_text(filter_label(self.lib_ui.filter))
                .show_ui(ui, |ui| {
                    let mut opts = vec![Filter::All];
                    opts.extend(Emotion::ALL.iter().map(|e| Filter::Emotion(*e)));
                    opts.extend(Gesture::ALL.iter().map(|g| Filter::Gesture(*g)));
                    opts.extend([Filter::Manual, Filter::Disabled, Filter::Errors]);
                    for f in opts {
                        ui.selectable_value(&mut self.lib_ui.filter, f, filter_label(f));
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut self.lib_ui.search)
                    .hint_text(t.search)
                    .desired_width(140.0),
            );
        });

        // Bulk actions
        if !self.lib_ui.multi.is_empty() {
            let ids: Vec<Uuid> = self.lib_ui.multi.iter().copied().collect();
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{}: {}", t.selected_n, ids.len()));
                if ui.button(t.bulk_enable).clicked() {
                    for id in &ids {
                        if let Some(m) = self.library.get_mut(*id) {
                            m.enabled = true;
                        }
                    }
                    self.library.touch();
                    self.publish_library();
                }
                if ui.button(t.bulk_disable).clicked() {
                    for id in &ids {
                        if let Some(m) = self.library.get_mut(*id) {
                            m.enabled = false;
                        }
                    }
                    self.library.touch();
                    self.publish_library();
                }
                if ui.button(t.bulk_delete).clicked() {
                    self.lib_ui.confirm_delete = Some(ids.clone());
                }
            });
            ui.horizontal_wrapped(|ui| {
                let mut trig = self
                    .lib_ui
                    .bulk_trigger
                    .clone()
                    .unwrap_or_else(default_trigger);
                trigger_editor(ui, "bulk_trig", &mut trig);
                self.lib_ui.bulk_trigger = Some(trig.clone());
                if ui.button(t.bulk_add_trigger).clicked() {
                    for id in &ids {
                        if let Some(m) = self.library.get_mut(*id) {
                            if !m.triggers.contains(&trig) {
                                m.triggers.push(trig.clone());
                            }
                        }
                    }
                    self.library.touch();
                    self.publish_library();
                }
            });
            ui.separator();
        }

        let building: HashSet<Uuid> = self.imports.values().filter_map(|p| p.meme).collect();
        let pending: Vec<(String, f32)> = self
            .imports
            .values()
            .filter(|p| p.meme.is_none())
            .map(|p| (p.name.clone(), p.fraction))
            .collect();
        let search = self.lib_ui.search.to_lowercase();
        let memes: Vec<Meme> = self
            .library
            .memes
            .iter()
            .filter(|m| {
                matches_filter(
                    m,
                    self.lib_ui.filter,
                    self.library.broken.contains_key(&m.id),
                )
            })
            .filter(|m| search.is_empty() || m.name.to_lowercase().contains(&search))
            .cloned()
            .collect();
        let ctx = ui.ctx().clone();
        egui::ScrollArea::vertical()
            .id_salt("lib_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (name, f) in &pending {
                    ui.add(egui::ProgressBar::new(*f).text(format!("{} {name}", t.importing)));
                }
                if memes.is_empty() && pending.is_empty() {
                    ui.label(RichText::new(t.empty_library).weak());
                }
                for m in &memes {
                    let selected = self.lib_ui.selected == Some(m.id);
                    let frame = egui::Frame::new()
                        .inner_margin(4.0)
                        .corner_radius(6.0)
                        .fill(if selected {
                            ui.visuals().selection.bg_fill.linear_multiply(0.5)
                        } else {
                            Color32::TRANSPARENT
                        });
                    let resp = frame
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let mut checked = self.lib_ui.multi.contains(&m.id);
                                if ui.checkbox(&mut checked, "").changed() {
                                    if checked {
                                        self.lib_ui.multi.insert(m.id);
                                    } else {
                                        self.lib_ui.multi.remove(&m.id);
                                    }
                                }
                                let path = self.library.paths.thumb(m.id);
                                match self.thumbs.get(&ctx, m.id, &path) {
                                    Some(tex) => {
                                        ui.add(
                                            egui::Image::new(&tex)
                                                .fit_to_exact_size(Vec2::splat(44.0))
                                                .maintain_aspect_ratio(true),
                                        );
                                    }
                                    None => {
                                        ui.add_sized([44.0, 44.0], egui::Label::new("…"));
                                    }
                                }
                                ui.vertical(|ui| {
                                    let mut title = format!("{} {}", m.kind.icon(), m.name);
                                    if !m.enabled {
                                        title.push_str(" (вимк.)");
                                    }
                                    let txt = if m.enabled {
                                        RichText::new(title).strong()
                                    } else {
                                        RichText::new(title).weak()
                                    };
                                    ui.label(txt);
                                    let mut badges: Vec<String> =
                                        m.triggers.iter().map(|t| t.icon()).collect();
                                    if badges.is_empty() {
                                        badges.push("✋ вручну".into());
                                    }
                                    if let Some(h) = &m.hotkey {
                                        badges.push(format!("⌨ {h}"));
                                    }
                                    ui.label(RichText::new(badges.join("  ")).small());
                                    if let Some(err) = self.library.broken.get(&m.id) {
                                        ui.colored_label(
                                            Color32::from_rgb(255, 140, 100),
                                            format!("⚠ {err}"),
                                        );
                                    }
                                    if building.contains(&m.id)
                                        || self.library.building.contains(&m.id)
                                    {
                                        let f = self
                                            .imports
                                            .values()
                                            .find(|p| p.meme == Some(m.id))
                                            .map(|p| p.fraction)
                                            .unwrap_or(0.0);
                                        ui.add(
                                            egui::ProgressBar::new(f)
                                                .desired_width(150.0)
                                                .text(t.ed_rebuilding),
                                        );
                                    }
                                });
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if resp.clicked() {
                        if self.lib_ui.selected != Some(m.id) {
                            self.lib_ui.capturing_hotkey = false;
                            self.lib_ui.hotkey_error = None;
                        }
                        self.lib_ui.selected = Some(m.id);
                    }
                }
            });
    }

    fn editor_ui(&mut self, ui: &mut egui::Ui) {
        let t = tr();
        let Some(id) = self.lib_ui.selected else {
            ui.label(RichText::new(t.nothing_selected).weak());
            return;
        };
        let Some(orig) = self.library.get(id).cloned() else {
            self.lib_ui.selected = None;
            return;
        };
        let mut m = orig.clone();
        let ctx = ui.ctx().clone();
        let broken = self.library.broken.get(&id).cloned();
        let busy = self.library.building.contains(&id);

        // 1. Preview
        ui.label(RichText::new(t.ed_preview).strong());
        if let Some(err) = &broken {
            ui.colored_label(
                Color32::from_rgb(255, 140, 100),
                format!("{}: {err}", t.broken),
            );
        }
        if !busy && broken.is_none() {
            self.editor_preview
                .ensure(&ctx, id, &self.library.paths.clip(id));
        }
        let bg = self.editor_preview.background(&ctx, &self.shared);
        let width = ui.available_width().min(480.0);
        let [bw, bh] = if self.editor_preview.bg_size[0] > 0.0 {
            self.editor_preview.bg_size
        } else {
            [16.0, 9.0]
        };
        let size = Vec2::new(width, width * bh / bw);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        match &bg {
            Some(tex) => {
                painter.image(
                    tex.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                painter.rect_filled(rect, 4.0, Color32::from_gray(40));
            }
        }
        let (corner, sp, mp) = match &m.overlay {
            Some(o) => (o.corner, o.size_pct, o.margin_pct),
            None => (
                self.config.overlay.corner,
                self.config.overlay.size_pct,
                self.config.overlay.margin_pct,
            ),
        };
        let fs = self.editor_preview.frame_size;
        if fs[0] > 0.0 {
            let pl = placement(
                rect.width() as u32,
                rect.height() as u32,
                fs[0] as u32,
                fs[1] as u32,
                corner,
                sp,
                mp,
            );
            if let Some(tex) = self.editor_preview.current(m.speed()) {
                let r = egui::Rect::from_min_size(
                    rect.min + Vec2::new(pl.x as f32, pl.y as f32),
                    Vec2::new(pl.w as f32, pl.h as f32),
                );
                painter.image(
                    tex.id(),
                    r,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(broken.is_none() && !busy, egui::Button::new(t.ed_test))
                .clicked()
            {
                self.pipeline.test_meme(id);
            }
            ui.label(
                RichText::new(format!(
                    "{}: {}×{}, {} кадр., {:.1} с",
                    t.ed_info,
                    m.media.width,
                    m.media.height,
                    m.media.frame_count,
                    m.media.clip_duration_ms as f32 / 1000.0
                ))
                .small()
                .weak(),
            );
        });
        ui.separator();

        // 2. Name / enabled
        ui.horizontal(|ui| {
            ui.label(t.ed_name);
            ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(220.0));
            ui.checkbox(&mut m.enabled, t.ed_enabled);
        });
        ui.separator();

        // 3. Triggers
        ui.label(RichText::new(t.ed_triggers).strong());
        let det = self.shared.detection.load_full();
        let mut remove: Option<usize> = None;
        for (i, trig) in m.triggers.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                trigger_editor(ui, ("trig", id, i), trig);
                if trigger_active(
                    trig,
                    &det,
                    self.config.overlay.show_on_neutral
                        || matches!(
                            trig,
                            Trigger::Emotion {
                                emotion: Emotion::Neutral,
                                ..
                            }
                        ),
                ) {
                    ui.colored_label(Color32::LIGHT_GREEN, t.trig_active);
                }
                if ui.small_button("✖").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            m.triggers.remove(i);
        }
        if m.triggers.is_empty() {
            ui.label(RichText::new(t.ed_manual_only).weak());
        }
        if ui.button(t.ed_add_trigger).clicked() {
            m.triggers.push(default_trigger());
        }
        ui.separator();

        // 4. Playback
        ui.label(RichText::new(t.ed_show).strong());
        ui.horizontal_wrapped(|ui| {
            let mode = match m.playback {
                Playback::WhileActive => 0,
                Playback::Once => 1,
                Playback::FixedDuration { .. } => 2,
                Playback::Loop => 3,
            };
            let mut nm = mode;
            egui::ComboBox::from_id_salt(("play", id))
                .selected_text([t.play_while, t.play_once, t.play_fixed, t.play_loop][mode])
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut nm, 0, t.play_while);
                    ui.selectable_value(&mut nm, 1, t.play_once);
                    ui.selectable_value(&mut nm, 2, t.play_fixed);
                    ui.selectable_value(&mut nm, 3, t.play_loop);
                });
            if nm != mode {
                m.playback = match nm {
                    0 => Playback::WhileActive,
                    1 => Playback::Once,
                    2 => Playback::FixedDuration { ms: 3000 },
                    _ => Playback::Loop,
                };
            }
            if let Playback::FixedDuration { ms } = &mut m.playback {
                let mut s = *ms as f32 / 1000.0;
                if ui
                    .add(
                        egui::DragValue::new(&mut s)
                            .range(0.5..=60.0)
                            .speed(0.1)
                            .suffix(" с"),
                    )
                    .changed()
                {
                    *ms = (s * 1000.0) as u64;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(t.ed_priority);
            ui.add(egui::DragValue::new(&mut m.priority).range(-100..=100));
            ui.label(t.ed_weight);
            ui.add(egui::DragValue::new(&mut m.weight).range(1..=100));
            ui.label(t.ed_cooldown);
            let mut cd = m.cooldown_ms as f32 / 1000.0;
            if ui
                .add(egui::DragValue::new(&mut cd).range(0.0..=600.0).speed(0.5))
                .changed()
            {
                m.cooldown_ms = (cd * 1000.0) as u64;
            }
        });
        ui.separator();

        // 5. Hotkey
        ui.horizontal(|ui| {
            ui.label(t.ed_hotkey);
            let label = if self.lib_ui.capturing_hotkey {
                t.ed_hotkey_press.to_string()
            } else {
                m.hotkey.clone().unwrap_or_else(|| "—".into())
            };
            if ui.button(label).clicked() {
                self.lib_ui.capturing_hotkey = !self.lib_ui.capturing_hotkey;
                self.lib_ui.hotkey_error = None;
            }
            if m.hotkey.is_some() && ui.small_button(t.ed_hotkey_clear).clicked() {
                m.hotkey = None;
            }
        });
        if self.lib_ui.capturing_hotkey {
            let pressed = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, mods)) = pressed {
                self.lib_ui.capturing_hotkey = false;
                if key != Key::Escape {
                    let combo = hotkey_string(key, mods);
                    let reserved = !mods.any()
                        && matches!(
                            key,
                            Key::Num0
                                | Key::Num1
                                | Key::Num2
                                | Key::Num3
                                | Key::Num4
                                | Key::Num5
                                | Key::Num6
                                | Key::Num7
                                | Key::Num8
                                | Key::A
                                | Key::M
                        );
                    if reserved {
                        self.lib_ui.hotkey_error = Some(t.ed_hotkey_reserved.into());
                    } else if let Some(other) = self.library.hotkey_conflict(id, &combo) {
                        self.lib_ui.hotkey_error =
                            Some(format!("{} «{}»", t.ed_hotkey_conflict, other.name));
                    } else {
                        m.hotkey = Some(combo);
                    }
                }
            }
        }
        if let Some(e) = &self.lib_ui.hotkey_error {
            ui.colored_label(Color32::from_rgb(255, 140, 100), e);
        }
        ui.separator();

        // 6. Look
        ui.label(RichText::new(t.ed_look).strong());
        let mut custom = m.overlay.is_some();
        ui.horizontal(|ui| {
            if ui.radio(!custom, t.ed_look_global).clicked() {
                custom = false;
            }
            if ui.radio(custom, t.ed_look_custom).clicked() {
                custom = true;
            }
        });
        if custom && m.overlay.is_none() {
            m.overlay = Some(OverlayOverride {
                corner: self.config.overlay.corner,
                size_pct: self.config.overlay.size_pct,
                margin_pct: self.config.overlay.margin_pct,
            });
        } else if !custom {
            m.overlay = None;
        }
        if let Some(o) = &mut m.overlay {
            egui::ComboBox::from_id_salt(("corner", id))
                .selected_text(corner_name(o.corner))
                .show_ui(ui, |ui| {
                    for c in Corner::ALL {
                        ui.selectable_value(&mut o.corner, c, corner_name(c));
                    }
                });
            ui.add(
                egui::Slider::new(&mut o.size_pct, 5.0..=80.0)
                    .text(t.size)
                    .integer(),
            );
            ui.add(
                egui::Slider::new(&mut o.margin_pct, 0.0..=20.0)
                    .text(t.margin)
                    .integer(),
            );
        }
        ui.separator();

        // 7. Video / animation options (applied with a cache rebuild)
        let mut apply: Option<VideoOptions> = None;
        // Chroma key is useful for stills/GIFs too; trim only for video, speed for animated.
        {
            ui.label(RichText::new(t.ed_video).strong());
            let stored = m.video.clone().unwrap_or_default();
            if self
                .lib_ui
                .video_draft
                .as_ref()
                .map(|(i, _)| *i != id)
                .unwrap_or(true)
            {
                self.lib_ui.video_draft = Some((id, stored.clone()));
            }
            let max_len = self.config.library.max_clip_seconds as f32;
            if let Some((_, draft)) = &mut self.lib_ui.video_draft {
                if m.kind == MemeKind::Video {
                    if let Some(tex) =
                        self.editor_preview
                            .timeline(&ctx, id, &self.library.paths.timeline(id))
                    {
                        let w = ui.available_width().min(480.0);
                        let ts = tex.resolution_vec2();
                        ui.add(
                            egui::Image::new(&tex)
                                .fit_to_exact_size(Vec2::new(w, w * ts.y / ts.x.max(1.0))),
                        );
                    }
                    let dur = (m.media.source_duration_ms as f32 / 1000.0).max(0.1);
                    let mut s = draft.trim_start_ms as f32 / 1000.0;
                    let mut e = if draft.trim_end_ms == 0 {
                        dur.min(max_len)
                    } else {
                        draft.trim_end_ms as f32 / 1000.0
                    };
                    if ui
                        .add(
                            egui::Slider::new(&mut s, 0.0..=dur)
                                .text(t.ed_trim_start)
                                .step_by(0.1),
                        )
                        .changed()
                    {
                        if e - s > max_len {
                            e = s + max_len;
                        }
                        if e <= s {
                            e = (s + 0.1).min(dur);
                        }
                    }
                    if ui
                        .add(
                            egui::Slider::new(&mut e, 0.0..=dur)
                                .text(t.ed_trim_end)
                                .step_by(0.1),
                        )
                        .changed()
                    {
                        if e - s > max_len {
                            s = e - max_len;
                        }
                        if e <= s {
                            s = (e - 0.1).max(0.0);
                        }
                    }
                    draft.trim_start_ms = (s * 1000.0) as u64;
                    draft.trim_end_ms = (e * 1000.0) as u64;
                }
                if m.kind != MemeKind::Image {
                    ui.add(
                        egui::Slider::new(&mut draft.speed, 0.5..=2.0)
                            .text(t.ed_speed)
                            .step_by(0.05),
                    );
                }
                let mut ck = draft.chroma_key.is_some();
                if ui.checkbox(&mut ck, t.ed_chroma).changed() {
                    draft.chroma_key = if ck { Some(ChromaKey::default()) } else { None };
                }
                if let Some(key) = &mut draft.chroma_key {
                    ui.label(RichText::new(t.ed_chroma_pick).small().weak());
                    ui.horizontal(|ui| {
                        if let Some((tex, img)) = self.editor_preview.source(
                            &ctx,
                            id,
                            &self.library.paths.source_preview(id),
                        ) {
                            let ts = tex.resolution_vec2();
                            let w = 220.0f32;
                            let resp = ui.add(
                                egui::Image::new(tex)
                                    .fit_to_exact_size(Vec2::new(w, w * ts.y / ts.x.max(1.0)))
                                    .sense(Sense::click()),
                            );
                            if resp.clicked() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    let u = ((pos.x - resp.rect.left()) / resp.rect.width())
                                        .clamp(0.0, 0.999);
                                    let v = ((pos.y - resp.rect.top()) / resp.rect.height())
                                        .clamp(0.0, 0.999);
                                    let px = img.get_pixel(
                                        (u * img.width() as f32) as u32,
                                        (v * img.height() as f32) as u32,
                                    );
                                    key.color = [px[0], px[1], px[2]];
                                }
                            }
                        }
                        ui.vertical(|ui| {
                            let mut c = Color32::from_rgb(key.color[0], key.color[1], key.color[2]);
                            if ui.color_edit_button_srgba(&mut c).changed() {
                                key.color = [c.r(), c.g(), c.b()];
                            }
                            ui.add(
                                egui::Slider::new(&mut key.tolerance, 0.02..=0.9)
                                    .text(t.ed_tolerance),
                            );
                            ui.add(
                                egui::Slider::new(&mut key.softness, 0.0..=0.5).text(t.ed_softness),
                            );
                        });
                    });
                }
                let differs = *draft != stored;
                if ui
                    .add_enabled(differs && !busy, egui::Button::new(t.ed_apply))
                    .clicked()
                {
                    apply = Some(draft.clone());
                }
                if busy {
                    ui.label(t.ed_rebuilding);
                }
            }
        }
        ui.separator();

        // 8. Actions
        let mut duplicate = false;
        let mut replace: Option<std::path::PathBuf> = None;
        ui.horizontal_wrapped(|ui| {
            duplicate = ui.button(t.ed_duplicate).clicked();
            if ui.button(t.ed_replace).clicked() {
                let exts: Vec<&str> = crate::memes::decode::IMAGE_EXTS
                    .iter()
                    .chain(crate::memes::decode::VIDEO_EXTS.iter())
                    .copied()
                    .collect();
                replace = rfd::FileDialog::new()
                    .add_filter(t.file_filter_media, &exts)
                    .pick_file();
            }
            if ui.button(t.ed_reveal).clicked() {
                crate::platform::reveal_in_file_manager(&self.library.paths.file(&m));
            }
            if ui.button(t.ed_delete).clicked() {
                self.lib_ui.confirm_delete = Some(vec![id]);
            }
        });

        // Commit
        if let Some(v) = apply {
            let needs_rebuild = {
                let old = m.video.clone().unwrap_or_default();
                old.trim_start_ms != v.trim_start_ms
                    || old.trim_end_ms != v.trim_end_ms
                    || old.chroma_key != v.chroma_key
            };
            m.video = Some(v);
            self.commit_meme(m.clone());
            if needs_rebuild {
                self.rebuild_meme(m.clone());
            }
            self.editor_preview.restart();
        } else if m != orig {
            self.commit_meme(m.clone());
        }
        if duplicate {
            if let Some(new) = self.library.duplicate(id) {
                self.lib_ui.selected = Some(new);
                self.publish_library();
            }
        }
        if let Some(p) = replace {
            self.library.building.insert(id);
            let job = self.importer.replace_file(m.clone(), p);
            self.imports.insert(
                job,
                super::ImportProgress {
                    name: m.name.clone(),
                    fraction: 0.0,
                    meme: Some(id),
                },
            );
            self.editor_preview.invalidate(id);
            self.publish_library();
        }
    }

    pub(super) fn library_modals(&mut self, ctx: &egui::Context) {
        let Some(ids) = self.lib_ui.confirm_delete.clone() else {
            return;
        };
        let t = tr();
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| self.library.get(*id).map(|m| m.name.clone()))
            .collect();
        let mut done = None;
        egui::Modal::new(egui::Id::unique("confirm_delete")).show(ctx, |ui| {
            ui.heading(format!("{} ({})?", t.ed_delete_confirm, names.len()));
            for n in names.iter().take(8) {
                ui.label(format!("• {n}"));
            }
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new(t.yes_delete).color(Color32::from_rgb(255, 120, 110)))
                    .clicked()
                {
                    done = Some(true);
                }
                if ui.button(t.cancel).clicked() {
                    done = Some(false);
                }
            });
        });
        match done {
            Some(true) => {
                self.lib_ui.confirm_delete = None;
                self.delete_memes(&ids);
            }
            Some(false) => self.lib_ui.confirm_delete = None,
            None => {}
        }
    }
}
