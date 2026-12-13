//! Meme compositing: placement, alpha blending, decoration and timed clip playback.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fast_image_resize::Resizer;
use parking_lot::{Condvar, Mutex};
use uuid::Uuid;

use crate::config::Corner;
use crate::frame::RgbFrame;
use crate::memes::clip::{frame_at, ClipReader};

/// Content rectangle of a meme inside the output frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// Where a `meme_w×meme_h` meme goes in a `frame_w×frame_h` frame.
/// Width = `size_pct`% of frame width (aspect kept, height capped at 90%),
/// margin = `margin_pct`% of the smaller frame dimension.
pub fn placement(
    frame_w: u32,
    frame_h: u32,
    meme_w: u32,
    meme_h: u32,
    corner: Corner,
    size_pct: f32,
    margin_pct: f32,
) -> Placement {
    let aspect = meme_w.max(1) as f32 / meme_h.max(1) as f32;
    let mut w = (frame_w as f32 * size_pct / 100.0).max(8.0);
    let mut h = w / aspect;
    let max_h = frame_h as f32 * 0.9;
    if h > max_h {
        h = max_h;
        w = h * aspect;
    }
    let (w, h) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    let margin = (frame_w.min(frame_h) as f32 * margin_pct / 100.0).round() as i32;
    let (fw, fh) = (frame_w as i32, frame_h as i32);
    let (x, y) = match corner {
        Corner::BottomRight => (fw - w as i32 - margin, fh - h as i32 - margin),
        Corner::BottomLeft => (margin, fh - h as i32 - margin),
        Corner::TopRight => (fw - w as i32 - margin, margin),
        Corner::TopLeft => (margin, margin),
    };
    Placement { x, y, w, h }
}

/// Alpha-blend an RGBA image onto an RGB frame at (x, y), clipped to the frame.
/// Only the meme rectangle is touched.
pub fn blend_rgba(dst: &mut RgbFrame, src: &[u8], sw: u32, sh: u32, x: i32, y: i32, opacity: f32) {
    let op = (opacity.clamp(0.0, 1.0) * 256.0) as u32;
    if op == 0 {
        return;
    }
    let (dw, dh) = (dst.width as i32, dst.height as i32);
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + sw as i32).min(dw);
    let y1 = (y + sh as i32).min(dh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let span = (x1 - x0) as usize;
    for row in y0..y1 {
        let sy = (row - y) as usize;
        let sx = (x0 - x) as usize;
        let s = &src[(sy * sw as usize + sx) * 4..(sy * sw as usize + sx + span) * 4];
        let d_off = (row as usize * dw as usize + x0 as usize) * 3;
        let d = &mut dst.data[d_off..d_off + span * 3];
        for (sp, dp) in s
            .as_chunks::<4>()
            .0
            .iter()
            .zip(d.as_chunks_mut::<3>().0.iter_mut())
        {
            let a = (sp[3] as u32 * op) >> 8; // 0..255
            if a == 0 {
                continue;
            }
            if a >= 255 {
                dp.copy_from_slice(&sp[..3]);
                continue;
            }
            let ia = 255 - a;
            for c in 0..3 {
                dp[c] = ((sp[c] as u32 * a + dp[c] as u32 * ia + 127) / 255) as u8;
            }
        }
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Signed distance from point (px,py) to a rounded rect centred at origin.
fn rounded_rect_sdf(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = px.abs() - hw + r;
    let qy = py.abs() - hh + r;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// Add rounded corners and a soft drop shadow to an opaque RGBA image.
/// Returns (new buffer, new width, new height, padding on each side).
pub fn decorate(rgba: &[u8], w: u32, h: u32) -> (Vec<u8>, u32, u32, u32) {
    let radius = (w.min(h) as f32 * 0.06).clamp(4.0, 24.0);
    let pad = (w.min(h) as f32 * 0.05).clamp(4.0, 18.0) as u32;
    let (nw, nh) = (w + pad * 2, h + pad * 2);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
    let shadow_dy = pad as f32 * 0.35;
    for oy in 0..nh {
        for ox in 0..nw {
            let px = ox as f32 + 0.5 - nw as f32 / 2.0;
            let py = oy as f32 + 0.5 - nh as f32 / 2.0;
            let o = ((oy * nw + ox) * 4) as usize;
            // Shadow underneath.
            let ds = rounded_rect_sdf(px, py - shadow_dy, hw, hh, radius);
            let sa = 0.40 * (1.0 - smoothstep(-(pad as f32) * 0.3, pad as f32, ds));
            // Image with anti-aliased rounded mask.
            let d = rounded_rect_sdf(px, py, hw, hh, radius);
            let ma = (0.5 - d).clamp(0.0, 1.0);
            let sx = ox as i64 - pad as i64;
            let sy = oy as i64 - pad as i64;
            let (mut r, mut g, mut b, mut ia) = (0.0, 0.0, 0.0, 0.0);
            if ma > 0.0 && sx >= 0 && sy >= 0 && (sx as u32) < w && (sy as u32) < h {
                let i = ((sy as u32 * w + sx as u32) * 4) as usize;
                r = rgba[i] as f32;
                g = rgba[i + 1] as f32;
                b = rgba[i + 2] as f32;
                ia = ma * rgba[i + 3] as f32 / 255.0;
            }
            // "Over" composite image over black shadow (straight alpha).
            let out_a = ia + sa * (1.0 - ia);
            if out_a > 0.0 {
                out[o] = (r * ia / out_a).round() as u8;
                out[o + 1] = (g * ia / out_a).round() as u8;
                out[o + 2] = (b * ia / out_a).round() as u8;
                out[o + 3] = (out_a * 255.0).round() as u8;
            }
        }
    }
    (out, nw, nh, pad)
}

/// A meme frame ready to blend: scaled (and possibly decorated).
pub struct ScaledFrame {
    pub w: u32,
    pub h: u32,
    pub pad: u32,
    pub rgba: Vec<u8>,
}

struct PlayerShared {
    cache: Mutex<HashMap<usize, Arc<ScaledFrame>>>,
    wake: Condvar,
    playhead: AtomicUsize,
    stop: AtomicBool,
    failed: AtomicBool,
}

/// Plays one clip at a fixed target size. A background worker decodes and
/// scales frames ahead of the playhead; short clips are fully cached.
pub struct MemePlayer {
    pub meme_id: Uuid,
    pub generation: u64,
    pub target: (u32, u32),
    pub decorated: bool,
    started: Instant,
    pts: Vec<u32>,
    duration_ms: u64,
    speed: f32,
    looping: bool,
    shared: Arc<PlayerShared>,
    worker: Option<std::thread::JoinHandle<()>>,
    last: Option<Arc<ScaledFrame>>,
    pub has_alpha: bool,
    pub src_size: (u32, u32),
}

/// Clips under this many decoded bytes (at target size) are fully kept in RAM.
const FULL_CACHE_BYTES: u64 = 20 * 1024 * 1024;
const READ_AHEAD: usize = 6;

pub struct PlayerParams {
    pub meme_id: Uuid,
    pub generation: u64,
    pub clip_path: PathBuf,
    pub target: (u32, u32),
    pub decorate_opaque: bool,
    pub speed: f32,
    pub looping: bool,
    pub started: Instant,
}

impl MemePlayer {
    pub fn open(p: PlayerParams) -> anyhow::Result<MemePlayer> {
        let mut reader = ClipReader::open(&p.clip_path)?;
        let has_alpha = reader.header.has_alpha;
        let decorated = p.decorate_opaque && !has_alpha;
        let (tw, th) = (p.target.0.max(1), p.target.1.max(1));
        let pts = reader.pts();
        let n = pts.len();
        let duration_ms = reader.header.duration_ms;
        let src_size = (reader.header.width, reader.header.height);
        let full_cache = (tw as u64 * th as u64 * 4 * n as u64) <= FULL_CACHE_BYTES;

        let mut resizer = Resizer::new();
        let mut buf = Vec::new();
        // Decode the first frame synchronously so the meme appears without delay.
        let first = Arc::new(scale_frame(
            &mut reader,
            0,
            &mut buf,
            &mut resizer,
            tw,
            th,
            decorated,
        )?);
        let shared = Arc::new(PlayerShared {
            cache: Mutex::new(HashMap::from([(0usize, first.clone())])),
            wake: Condvar::new(),
            playhead: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        });
        let worker = if n > 1 {
            let sh = shared.clone();
            let looping = p.looping;
            Some(
                std::thread::Builder::new()
                    .name("meme-player".into())
                    .spawn(move || {
                        player_worker(sh, reader, n, tw, th, decorated, full_cache, looping);
                    })?,
            )
        } else {
            None
        };
        Ok(MemePlayer {
            meme_id: p.meme_id,
            generation: p.generation,
            target: (tw, th),
            decorated,
            started: p.started,
            pts,
            duration_ms,
            speed: p.speed,
            looping: p.looping,
            shared,
            worker,
            last: Some(first),
            has_alpha,
            src_size,
        })
    }

    pub fn started(&self) -> Instant {
        self.started
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }

    /// Whether a non-looping clip has played to the end.
    pub fn finished(&self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.started).as_millis() as u64;
        frame_at(
            &self.pts,
            self.duration_ms,
            elapsed,
            self.speed,
            self.looping,
        )
        .is_none()
    }

    /// Frame for `now`, or the last available one if the worker is behind.
    pub fn frame(&mut self, now: Instant) -> Option<Arc<ScaledFrame>> {
        let elapsed = now.saturating_duration_since(self.started).as_millis() as u64;
        let idx = match frame_at(
            &self.pts,
            self.duration_ms,
            elapsed,
            self.speed,
            self.looping,
        ) {
            Some(i) => i,
            // Once-clips hold their last frame until the selector removes them.
            None => self.pts.len().saturating_sub(1),
        };
        if self.pts.len() > 1 && self.shared.playhead.swap(idx, Ordering::Relaxed) != idx {
            self.shared.wake.notify_one();
        }
        if let Some(f) = self.shared.cache.lock().get(&idx) {
            self.last = Some(f.clone());
        }
        self.last.clone()
    }
}

impl Drop for MemePlayer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.wake.notify_all();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

fn scale_frame(
    reader: &mut ClipReader,
    i: usize,
    buf: &mut Vec<u8>,
    resizer: &mut Resizer,
    tw: u32,
    th: u32,
    decorated: bool,
) -> anyhow::Result<ScaledFrame> {
    reader.read_frame(i, buf)?;
    let (sw, sh) = (reader.header.width, reader.header.height);
    let mut scaled = vec![0u8; (tw * th * 4) as usize];
    if (sw, sh) == (tw, th) {
        scaled.copy_from_slice(buf);
    } else {
        crate::imgops::resize(resizer, buf, sw, sh, &mut scaled, tw, th, 4, None, false)?;
    }
    if decorated {
        let (rgba, w, h, pad) = decorate(&scaled, tw, th);
        Ok(ScaledFrame { w, h, pad, rgba })
    } else {
        Ok(ScaledFrame {
            w: tw,
            h: th,
            pad: 0,
            rgba: scaled,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn player_worker(
    sh: Arc<PlayerShared>,
    mut reader: ClipReader,
    n: usize,
    tw: u32,
    th: u32,
    decorated: bool,
    full_cache: bool,
    looping: bool,
) {
    let mut resizer = Resizer::new();
    let mut buf = Vec::new();
    while !sh.stop.load(Ordering::Relaxed) {
        let head = sh.playhead.load(Ordering::Relaxed);
        let span = if full_cache { n } else { READ_AHEAD.min(n) };
        let wanted: Vec<usize> = (0..span)
            .map(|k| head + k)
            .filter_map(|i| {
                if i < n {
                    Some(i)
                } else if looping {
                    Some(i % n)
                } else {
                    None
                }
            })
            .collect();
        let missing = {
            let mut cache = sh.cache.lock();
            if !full_cache {
                cache.retain(|k, _| wanted.contains(k) || *k == head.saturating_sub(1));
            }
            wanted.iter().copied().find(|i| !cache.contains_key(i))
        };
        match missing {
            Some(i) => match scale_frame(&mut reader, i, &mut buf, &mut resizer, tw, th, decorated)
            {
                Ok(f) => {
                    sh.cache.lock().insert(i, Arc::new(f));
                }
                Err(e) => {
                    tracing::warn!("clip frame {i} failed: {e}");
                    sh.failed.store(true, Ordering::Relaxed);
                    return;
                }
            },
            None => {
                let mut cache = sh.cache.lock();
                if sh.stop.load(Ordering::Relaxed) {
                    return;
                }
                sh.wake.wait_for(&mut cache, Duration::from_millis(30));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_corners() {
        let p = placement(1000, 600, 100, 100, Corner::BottomRight, 20.0, 5.0);
        assert_eq!((p.w, p.h), (200, 200));
        assert_eq!((p.x, p.y), (1000 - 200 - 30, 600 - 200 - 30));
        let p = placement(1000, 600, 100, 100, Corner::TopLeft, 20.0, 5.0);
        assert_eq!((p.x, p.y), (30, 30));
        let p = placement(1000, 600, 100, 100, Corner::TopRight, 20.0, 5.0);
        assert_eq!((p.x, p.y), (770, 30));
        let p = placement(1000, 600, 100, 100, Corner::BottomLeft, 20.0, 5.0);
        assert_eq!((p.x, p.y), (30, 370));
    }

    #[test]
    fn placement_keeps_aspect_and_caps_height() {
        let p = placement(1280, 720, 200, 100, Corner::BottomRight, 28.0, 0.0);
        assert_eq!(p.w, 358);
        assert_eq!(p.h, 179);
        // Very tall meme: height capped at 90% of frame.
        let p = placement(1280, 720, 100, 1000, Corner::TopLeft, 80.0, 0.0);
        assert_eq!(p.h, 648);
        assert!(p.w <= 65);
    }

    #[test]
    fn blend_opaque_and_transparent() {
        let mut f = RgbFrame::filled(4, 4, [10, 10, 10]);
        let src: Vec<u8> = [
            [255, 0, 0, 255],
            [0, 255, 0, 0],
            [0, 0, 255, 128],
            [255, 255, 255, 255],
        ]
        .concat();
        blend_rgba(&mut f, &src, 2, 2, 1, 1, 1.0);
        assert_eq!(f.pixel(1, 1), [255, 0, 0]);
        assert_eq!(f.pixel(2, 1), [10, 10, 10]);
        let p = f.pixel(1, 2);
        assert!(p[2] > 120 && p[2] < 135 && p[0] < 10, "{p:?}");
        assert_eq!(f.pixel(2, 2), [255, 255, 255]);
        // Untouched outside rect.
        assert_eq!(f.pixel(0, 0), [10, 10, 10]);
        assert_eq!(f.pixel(3, 3), [10, 10, 10]);
    }

    #[test]
    fn blend_opacity() {
        let mut f = RgbFrame::filled(1, 1, [0, 0, 0]);
        blend_rgba(&mut f, &[200, 200, 200, 255], 1, 1, 0, 0, 0.5);
        let p = f.pixel(0, 0);
        assert!((p[0] as i32 - 100).abs() <= 2, "{p:?}");
    }

    #[test]
    fn blend_clips_at_frame_edges() {
        let mut f = RgbFrame::filled(4, 4, [0, 0, 0]);
        let src = vec![255u8; 3 * 3 * 4];
        blend_rgba(&mut f, &src, 3, 3, -1, -1, 1.0);
        assert_eq!(f.pixel(0, 0), [255, 255, 255]);
        assert_eq!(f.pixel(1, 1), [255, 255, 255]);
        assert_eq!(f.pixel(2, 2), [0, 0, 0]);
        blend_rgba(&mut f, &src, 3, 3, 3, 3, 1.0);
        assert_eq!(f.pixel(3, 3), [255, 255, 255]);
        // Completely outside: no panic.
        blend_rgba(&mut f, &src, 3, 3, 100, -100, 1.0);
        blend_rgba(&mut f, &src, 3, 3, -10, 2, 1.0);
    }

    #[test]
    fn decorate_rounds_corners() {
        let src = vec![255u8; 100 * 60 * 4];
        let (out, w, h, pad) = decorate(&src, 100, 60);
        assert_eq!((w, h), (100 + 2 * pad, 60 + 2 * pad));
        let at = |x: u32, y: u32| out[((y * w + x) * 4 + 3) as usize];
        // Centre fully opaque, image corner (rounded) not fully opaque white.
        assert_eq!(at(w / 2, h / 2), 255);
        let ci = ((pad * w + pad) * 4) as usize;
        assert!(out[ci] < 255 || out[ci + 3] < 255);
        // Shadow below the image is semi-transparent black.
        let below = ((h - pad / 2) * w + w / 2) as usize * 4;
        assert!(out[below + 3] > 0 && out[below + 3] < 200 && out[below] == 0);
    }

    #[test]
    fn player_plays_clip() {
        use crate::memes::clip::ClipWriter;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.clip");
        let mut w = ClipWriter::create(&p, 8, 8, 0).unwrap();
        for i in 0..4u32 {
            let px: Vec<u8> = (0..64).flat_map(|_| [(i * 60) as u8, 0, 0, 255]).collect();
            w.push(&px, i * 100).unwrap();
        }
        w.finish(400).unwrap();
        let start = Instant::now();
        let mut player = MemePlayer::open(PlayerParams {
            meme_id: Uuid::nil(),
            generation: 1,
            clip_path: p,
            target: (4, 4),
            decorate_opaque: false,
            speed: 1.0,
            looping: false,
            started: start,
        })
        .unwrap();
        let f0 = player.frame(start).unwrap();
        assert_eq!((f0.w, f0.h), (4, 4));
        assert_eq!(f0.rgba[0], 0);
        // Wait for the worker to fill frame 2.
        let t2 = start + Duration::from_millis(250);
        let mut ok = false;
        for _ in 0..100 {
            let f = player.frame(t2).unwrap();
            if f.rgba[0] == 120 {
                ok = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(ok);
        assert!(!player.finished(t2));
        assert!(player.finished(start + Duration::from_millis(400)));
    }
}
