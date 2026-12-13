//! Design tokens and custom widgets from the redesign handoff
//! (`design_handoff_memecam_redesign/README.md`).

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Response,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};

// ---- Colours -------------------------------------------------------------

pub const BG_WINDOW: Color32 = Color32::from_rgb(0x16, 0x17, 0x18);
pub const BG_BAR: Color32 = Color32::from_rgb(0x1A, 0x1B, 0x1D);
pub const BG_PANEL: Color32 = Color32::from_rgb(0x1C, 0x1D, 0x1F);
pub const BG_MODAL: Color32 = Color32::from_rgb(0x1E, 0x1F, 0x21);
pub const BG_DARK: Color32 = Color32::from_rgb(0x14, 0x15, 0x16);
pub const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEC, 0xEE);
pub const TEXT_2: Color32 = Color32::from_rgb(0xA0, 0xA2, 0xA8);
pub const TEXT_3: Color32 = Color32::from_rgb(0x8A, 0x8C, 0x93);
pub const TEXT_MONO: Color32 = Color32::from_rgb(0x7D, 0x7F, 0x86);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x6F, 0x71, 0x78);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x0D, 0x0D, 0x0E);
pub const MEME_TEXT: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);

/// `rgba(255,255,255,a)`.
pub fn white_a(a: f32) -> Color32 {
    Color32::from_white_alpha((a * 255.0).round() as u8)
}

/// Unmultiplied `rgba(r,g,b,a)`.
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0).round() as u8)
}

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round() as u8)
}

/// CSS `oklch(L C H)` → sRGB.
pub fn oklch(l: f32, c: f32, h_deg: f32) -> Color32 {
    let h = h_deg.to_radians();
    let (a, b) = (c * h.cos(), c * h.sin());
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_35 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    let r = 4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3;
    let g = -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3;
    let bl = -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3;
    let enc = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        let v = if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    };
    Color32::from_rgb(enc(r), enc(g), enc(bl))
}

pub fn accent() -> Color32 {
    oklch(0.8, 0.15, 155.0)
}
pub fn accent_hover() -> Color32 {
    oklch(0.86, 0.14, 155.0)
}
pub fn live_red() -> Color32 {
    oklch(0.66, 0.21, 25.0)
}
pub fn live_red_text() -> Color32 {
    oklch(0.75, 0.19, 25.0)
}

/// Emotion/gesture dot colour; `None` hue = neutral grey.
pub fn dot_color(hue: Option<f32>) -> Color32 {
    match hue {
        Some(h) => oklch(0.75, 0.16, h),
        None => Color32::from_rgb(0x9A, 0x9C, 0xA3),
    }
}

/// Meme card background for a hue.
pub fn tone(hue: Option<f32>) -> Color32 {
    match hue {
        Some(h) => oklch(0.8, 0.14, h),
        None => oklch(0.72, 0.0, 0.0),
    }
}

// ---- Fonts ---------------------------------------------------------------

pub const MEDIUM: &str = "onest-medium";
pub const SEMIBOLD: &str = "onest-semibold";
pub const BOLD: &str = "onest-bold";
pub const MONO_MEDIUM: &str = "mono-medium";

#[derive(Clone, Copy)]
pub enum W {
    Regular,
    Medium,
    SemiBold,
}

pub fn font(size: f32, w: W) -> FontId {
    let family = match w {
        W::Regular => FontFamily::Proportional,
        W::Medium => FontFamily::Name(MEDIUM.into()),
        W::SemiBold => FontFamily::Name(SEMIBOLD.into()),
    };
    FontId::new(size, family)
}

pub fn mono(size: f32, medium: bool) -> FontId {
    FontId::new(
        size,
        if medium {
            FontFamily::Name(MONO_MEDIUM.into())
        } else {
            FontFamily::Monospace
        },
    )
}

/// Install Onest / JetBrains Mono (with egui's emoji fonts as fallback) and the dark theme.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(
            name.to_owned(),
            std::sync::Arc::new(FontData::from_static(bytes)),
        );
    };
    add(
        &mut fonts,
        "Onest-Regular",
        include_bytes!("../../assets/fonts/Onest-Regular.ttf"),
    );
    add(
        &mut fonts,
        "Onest-Medium",
        include_bytes!("../../assets/fonts/Onest-Medium.ttf"),
    );
    add(
        &mut fonts,
        "Onest-SemiBold",
        include_bytes!("../../assets/fonts/Onest-SemiBold.ttf"),
    );
    add(
        &mut fonts,
        "Onest-Bold",
        include_bytes!("../../assets/fonts/Onest-Bold.ttf"),
    );
    add(
        &mut fonts,
        "JBM-Regular",
        include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
    );
    add(
        &mut fonts,
        "JBM-Medium",
        include_bytes!("../../assets/fonts/JetBrainsMono-Medium.ttf"),
    );
    let prop_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_fallback = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let chain = |first: &str, rest: &[String]| -> Vec<String> {
        let mut v = vec![first.to_owned()];
        v.extend(rest.iter().cloned());
        v
    };
    fonts.families.insert(
        FontFamily::Proportional,
        chain("Onest-Regular", &prop_fallback),
    );
    fonts.families.insert(
        FontFamily::Name(MEDIUM.into()),
        chain("Onest-Medium", &prop_fallback),
    );
    fonts.families.insert(
        FontFamily::Name(SEMIBOLD.into()),
        chain("Onest-SemiBold", &prop_fallback),
    );
    fonts.families.insert(
        FontFamily::Name(BOLD.into()),
        chain("Onest-Bold", &prop_fallback),
    );
    fonts
        .families
        .insert(FontFamily::Monospace, chain("JBM-Regular", &mono_fallback));
    fonts.families.insert(
        FontFamily::Name(MONO_MEDIUM.into()),
        chain("JBM-Medium", &mono_fallback),
    );
    ctx.set_fonts(fonts);

    ctx.set_visuals(egui::Visuals::dark());
    ctx.all_styles_mut(|style| {
        use egui::TextStyle::*;
        style.text_styles = [
            (Heading, font(17.0, W::SemiBold)),
            (Body, font(14.0, W::Regular)),
            (Button, font(14.0, W::Regular)),
            (Small, font(12.0, W::Regular)),
            (Monospace, mono(12.0, false)),
        ]
        .into();
        let v = &mut style.visuals;
        v.panel_fill = BG_WINDOW;
        v.window_fill = BG_MODAL;
        v.extreme_bg_color = BG_WINDOW;
        v.faint_bg_color = white_a(0.025);
        v.override_text_color = Some(TEXT);
        v.hyperlink_color = accent();
        v.selection.bg_fill = with_alpha(accent(), 0.35);
        v.selection.stroke = Stroke::new(1.0, accent());
        v.window_corner_radius = CornerRadius::same(16);
        v.window_stroke = Stroke::new(1.0, white_a(0.08));
        v.menu_corner_radius = CornerRadius::same(10);
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        for (w, bg) in [
            (&mut v.widgets.inactive, white_a(0.06)),
            (&mut v.widgets.hovered, white_a(0.10)),
            (&mut v.widgets.active, white_a(0.14)),
            (&mut v.widgets.open, white_a(0.10)),
        ] {
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.corner_radius = CornerRadius::same(8);
            w.bg_stroke = Stroke::new(1.0, white_a(0.08));
            w.fg_stroke = Stroke::new(1.0, TEXT);
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, white_a(0.06));
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.noninteractive.corner_radius = CornerRadius::same(8);
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 7.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.slider_width = 180.0;
    });
}

// ---- Widgets -------------------------------------------------------------

pub struct BtnStyle {
    pub fill: Color32,
    pub hover_fill: Color32,
    pub stroke: Stroke,
    pub hover_stroke: Stroke,
    pub fg: Color32,
    pub radius: u8,
    pub pad: Vec2,
    pub font: FontId,
    pub hint: Option<(String, Color32)>,
    pub min_width: f32,
    pub height: Option<f32>,
}

impl BtnStyle {
    pub fn ghost() -> Self {
        Self {
            fill: white_a(0.06),
            hover_fill: white_a(0.10),
            stroke: Stroke::NONE,
            hover_stroke: Stroke::NONE,
            fg: TEXT,
            radius: 8,
            pad: Vec2::new(12.0, 7.0),
            font: font(13.0, W::Regular),
            hint: None,
            min_width: 0.0,
            height: None,
        }
    }
    pub fn outline(active: bool) -> Self {
        Self {
            fill: if active {
                white_a(0.12)
            } else {
                Color32::TRANSPARENT
            },
            hover_fill: if active { white_a(0.14) } else { white_a(0.03) },
            stroke: Stroke::new(1.0, white_a(0.10)),
            hover_stroke: Stroke::new(1.0, white_a(0.25)),
            fg: TEXT,
            radius: 9,
            pad: Vec2::new(14.0, 9.0),
            font: font(14.0, W::Regular),
            hint: None,
            min_width: 0.0,
            height: None,
        }
    }
    pub fn primary() -> Self {
        Self {
            fill: accent(),
            hover_fill: accent_hover(),
            stroke: Stroke::NONE,
            hover_stroke: Stroke::NONE,
            fg: ON_ACCENT,
            radius: 10,
            pad: Vec2::new(16.0, 12.0),
            font: font(14.0, W::SemiBold),
            hint: None,
            min_width: 0.0,
            height: None,
        }
    }
    pub fn hint(mut self, key: &str, color: Color32) -> Self {
        self.hint = Some((key.to_owned(), color));
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = Some(h);
        self
    }
    pub fn font(mut self, f: FontId) -> Self {
        self.font = f;
        self
    }
    pub fn pad(mut self, p: Vec2) -> Self {
        self.pad = p;
        self
    }
    pub fn radius(mut self, r: u8) -> Self {
        self.radius = r;
        self
    }
}

/// Custom-painted button: text + optional key hint (mono 11).
pub fn button(ui: &mut Ui, text: &str, s: &BtnStyle) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), s.font.clone(), s.fg);
    let hint_galley = s
        .hint
        .as_ref()
        .map(|(k, c)| ui.painter().layout_no_wrap(k.clone(), mono(11.0, true), *c));
    let gap = 8.0;
    let content_w = galley.size().x
        + hint_galley
            .as_ref()
            .map(|h| h.size().x + gap)
            .unwrap_or(0.0);
    let w = (content_w + s.pad.x * 2.0).max(s.min_width);
    let h = s.height.unwrap_or(galley.size().y + s.pad.y * 2.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same(s.radius),
            if hovered { s.hover_fill } else { s.fill },
            if hovered { s.hover_stroke } else { s.stroke },
            StrokeKind::Inside,
        );
        let x0 = rect.center().x - content_w / 2.0;
        let gy = rect.center().y - galley.size().y / 2.0;
        let gw = galley.size().x;
        p.galley(Pos2::new(x0, gy), galley, s.fg);
        if let Some(hg) = hint_galley {
            let hy = rect.center().y - hg.size().y / 2.0;
            p.galley(Pos2::new(x0 + gw + gap, hy), hg, Color32::PLACEHOLDER);
        }
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Pill with an optional coloured dot.
pub fn pill(
    ui: &mut Ui,
    dot: Option<Color32>,
    text: &str,
    fg: Color32,
    bg: Color32,
    font_id: FontId,
    pad: Vec2,
) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font_id, fg);
    let dot_w = if dot.is_some() { 7.0 + 8.0 } else { 0.0 };
    let size = Vec2::new(
        galley.size().x + dot_w + pad.x * 2.0,
        galley.size().y + pad.y * 2.0,
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    paint_pill(ui.painter(), rect, dot, galley, bg, pad);
    resp
}

pub fn paint_pill(
    p: &egui::Painter,
    rect: Rect,
    dot: Option<Color32>,
    galley: std::sync::Arc<egui::Galley>,
    bg: Color32,
    pad: Vec2,
) {
    p.rect_filled(rect, CornerRadius::same(255), bg);
    let mut x = rect.left() + pad.x;
    if let Some(c) = dot {
        p.circle_filled(Pos2::new(x + 3.5, rect.center().y), 3.5, c);
        x += 7.0 + 8.0;
    }
    p.galley(
        Pos2::new(x, rect.center().y - galley.size().y / 2.0),
        galley,
        Color32::PLACEHOLDER,
    );
}

/// Keyboard-key badge (mono 11, bordered).
pub fn kbd(ui: &mut Ui, key: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(key.to_owned(), mono(11.0, true), TEXT_2);
    let size = galley.size() + Vec2::new(12.0, 2.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0, white_a(0.12)),
        StrokeKind::Inside,
    );
    p.galley(
        rect.center() - galley.size() / 2.0,
        galley,
        Color32::PLACEHOLDER,
    );
    resp
}

/// Small rounded badge ("зараз", "в ефірі").
pub fn badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    pill(
        ui,
        None,
        text,
        fg,
        bg,
        font(11.0, W::Medium),
        Vec2::new(7.0, 2.0),
    )
}

/// iOS-style switch 36×20.
pub fn switch(ui: &mut Ui, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(36.0, 20.0), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, on, 0.2);
    let p = ui.painter();
    let track = lerp_color(white_a(0.15), accent(), t);
    p.rect_filled(rect, CornerRadius::same(255), track);
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    p.circle_filled(Pos2::new(x, rect.center().y), 8.0, Color32::WHITE);
    resp
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

/// Section title: 12/600 uppercase, letter-spaced look.
pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .font(font(12.0, W::SemiBold))
            .color(TEXT_2)
            .extra_letter_spacing(0.7),
    );
}

/// Toggle row from the settings tab: label + sub label on the left, switch on the right.
pub fn toggle_row(ui: &mut Ui, label: &str, sub: &str, value: &mut bool) -> bool {
    let mut changed = false;
    let w = ui.available_width();
    let resp = ui.allocate_ui_with_layout(
        Vec2::new(w, 44.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(egui::RichText::new(label).font(font(14.0, W::Regular)));
                ui.label(
                    egui::RichText::new(sub)
                        .font(font(12.0, W::Regular))
                        .color(TEXT_3),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                switch(ui, *value)
            })
            .inner
        },
    );
    let row = resp.response.interact(Sense::click());
    if resp.inner.clicked() || row.clicked() {
        *value = !*value;
        changed = true;
    }
    changed
}

/// Paint a texture covering `rect` (centre crop), with rounded corners.
pub fn paint_cover(
    p: &egui::Painter,
    rect: Rect,
    tex: &egui::TextureHandle,
    radius: u8,
    tint: Color32,
) {
    let [tw, th] = tex.resolution();
    let (tw, th) = (tw as f32, th as f32);
    let ra = rect.width() / rect.height();
    let ta = tw / th.max(1.0);
    let uv = if ta > ra {
        let w = ra / ta;
        Rect::from_min_max(
            Pos2::new((1.0 - w) / 2.0, 0.0),
            Pos2::new((1.0 + w) / 2.0, 1.0),
        )
    } else {
        let h = ta / ra;
        Rect::from_min_max(
            Pos2::new(0.0, (1.0 - h) / 2.0),
            Pos2::new(1.0, (1.0 + h) / 2.0),
        )
    };
    let shape = egui::epaint::RectShape::filled(rect, CornerRadius::same(radius), tint)
        .with_texture(tex.id(), uv);
    p.add(shape);
}

/// Diagonal stripes used as an empty-camera placeholder.
pub fn stripes(p: &egui::Painter, rect: Rect, radius: u8) {
    p.rect_filled(
        rect,
        CornerRadius::same(radius),
        Color32::from_rgb(0x1C, 0x1D, 0x1F),
    );
    let clip = p.with_clip_rect(rect.shrink(1.0));
    let step = 28.0;
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        let a = Pos2::new(x, rect.bottom());
        let b = Pos2::new(x + rect.height(), rect.top());
        clip.line_segment(
            [a, b],
            Stroke::new(10.0, Color32::from_rgb(0x20, 0x21, 0x24)),
        );
        x += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_matches_reference() {
        // Reference values from an independent OKLab implementation; the handoff's
        // hex codes (#4FD69A, #E5484D) are only rough approximations of the oklch tokens.
        assert_eq!(accent(), Color32::from_rgb(0x61, 0xDA, 0x92));
        assert_eq!(live_red(), Color32::from_rgb(0xF8, 0x4B, 0x4B));
        assert_eq!(oklch(1.0, 0.0, 0.0), Color32::WHITE);
    }
}
