//! Texture caches: library thumbnails and the meme editor's live preview.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureHandle, TextureOptions};
use fast_image_resize::Resizer;
use uuid::Uuid;

use crate::imgops;
use crate::memes::clip::{frame_at, ClipReader};

pub fn load_png_texture(
    ctx: &egui::Context,
    name: &str,
    path: &Path,
) -> Option<(TextureHandle, image::RgbaImage)> {
    let img = image::open(path).ok()?.to_rgba8();
    let ci = ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    Some((ctx.load_texture(name, ci, TextureOptions::LINEAR), img))
}

#[derive(Default)]
pub struct ThumbCache {
    map: HashMap<Uuid, Option<TextureHandle>>,
}

impl ThumbCache {
    pub fn get(&mut self, ctx: &egui::Context, id: Uuid, path: &Path) -> Option<TextureHandle> {
        self.map
            .entry(id)
            .or_insert_with(|| load_png_texture(ctx, &format!("thumb-{id}"), path).map(|(t, _)| t))
            .clone()
    }

    pub fn forget(&mut self, id: Uuid) {
        self.map.remove(&id);
    }
}

const EDITOR_MAX_SIDE: u32 = 240;
const EDITOR_MAX_FRAMES: usize = 200;

#[derive(Default)]
pub struct EditorPreview {
    meme: Option<Uuid>,
    frames: Vec<TextureHandle>,
    pts: Vec<u32>,
    duration_ms: u64,
    started: Option<Instant>,
    pub frame_size: [f32; 2],
    bg: Option<TextureHandle>,
    bg_at: Option<Instant>,
    pub bg_size: [f32; 2],
    source: Option<(Uuid, TextureHandle, image::RgbaImage)>,
    timeline: Option<(Uuid, Option<TextureHandle>)>,
}

impl EditorPreview {
    pub fn invalidate(&mut self, id: Uuid) {
        if self.meme == Some(id) {
            self.meme = None;
            self.frames.clear();
        }
        if self.source.as_ref().map(|s| s.0) == Some(id) {
            self.source = None;
        }
        if self.timeline.as_ref().map(|s| s.0) == Some(id) {
            self.timeline = None;
        }
    }

    /// Load the meme's cached clip (downscaled) as textures.
    pub fn ensure(&mut self, ctx: &egui::Context, id: Uuid, clip_path: &Path) {
        if self.meme == Some(id) {
            return;
        }
        self.meme = Some(id);
        self.frames.clear();
        self.pts.clear();
        self.started = Some(Instant::now());
        let Ok(mut reader) = ClipReader::open(clip_path) else {
            return;
        };
        let (w, h) = (reader.header.width, reader.header.height);
        let (tw, th) = imgops::fit_within(w, h, EDITOR_MAX_SIDE);
        self.frame_size = [tw as f32, th as f32];
        self.duration_ms = reader.header.duration_ms;
        let n = reader.index.len();
        let step = n.div_ceil(EDITOR_MAX_FRAMES).max(1);
        let mut resizer = Resizer::new();
        let mut buf = Vec::new();
        let mut small = vec![0u8; (tw * th * 4) as usize];
        let all_pts = reader.pts();
        for i in (0..n).step_by(step) {
            if reader.read_frame(i, &mut buf).is_err() {
                break;
            }
            if imgops::resize(&mut resizer, &buf, w, h, &mut small, tw, th, 4, None, false).is_err()
            {
                break;
            }
            let ci = ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &small);
            self.frames
                .push(ctx.load_texture(format!("ed-{id}-{i}"), ci, TextureOptions::LINEAR));
            self.pts.push(all_pts[i]);
        }
    }

    pub fn restart(&mut self) {
        self.started = Some(Instant::now());
    }

    pub fn current(&self, speed: f32) -> Option<&TextureHandle> {
        let el = self
            .started
            .map(|s| s.elapsed().as_millis() as u64)
            .unwrap_or(0);
        let i = frame_at(&self.pts, self.duration_ms, el, speed, true)?;
        self.frames.get(i)
    }

    /// Latest camera frame as background (refreshed once a second).
    pub fn background(
        &mut self,
        ctx: &egui::Context,
        shared: &crate::pipeline::Shared,
    ) -> Option<TextureHandle> {
        let stale = self
            .bg_at
            .map(|t| t.elapsed() > Duration::from_secs(1))
            .unwrap_or(true);
        if stale {
            if let Some(cam) = shared.latest.load_full() {
                let f = &cam.frame;
                let (tw, th) = imgops::fit_within(f.width, f.height, 480);
                let mut small = vec![0u8; (tw * th * 3) as usize];
                if imgops::resize(
                    &mut Resizer::new(),
                    &f.data,
                    f.width,
                    f.height,
                    &mut small,
                    tw,
                    th,
                    3,
                    None,
                    true,
                )
                .is_ok()
                {
                    let ci = ColorImage::from_rgb([tw as usize, th as usize], &small);
                    self.bg_size = [tw as f32, th as f32];
                    match &mut self.bg {
                        Some(t) => t.set(ci, TextureOptions::LINEAR),
                        None => {
                            self.bg = Some(ctx.load_texture("ed-bg", ci, TextureOptions::LINEAR))
                        }
                    }
                }
                self.bg_at = Some(Instant::now());
            }
        }
        self.bg.clone()
    }

    /// Source first frame for the chroma colour picker.
    pub fn source(
        &mut self,
        ctx: &egui::Context,
        id: Uuid,
        path: &Path,
    ) -> Option<(&TextureHandle, &image::RgbaImage)> {
        if self.source.as_ref().map(|s| s.0) != Some(id) {
            self.source =
                load_png_texture(ctx, &format!("src-{id}"), path).map(|(t, i)| (id, t, i));
        }
        self.source.as_ref().map(|(_, t, i)| (t, i))
    }

    pub fn timeline(
        &mut self,
        ctx: &egui::Context,
        id: Uuid,
        path: &Path,
    ) -> Option<TextureHandle> {
        if self.timeline.as_ref().map(|s| s.0) != Some(id) {
            self.timeline = Some((
                id,
                load_png_texture(ctx, &format!("tl-{id}"), path).map(|(t, _)| t),
            ));
        }
        self.timeline.as_ref().and_then(|(_, t)| t.clone())
    }
}
