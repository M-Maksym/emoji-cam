//! Background import: copy the file into the library, build the cached clip,
//! generate thumbnails. Runs on its own thread; reports through a channel.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use fast_image_resize::Resizer;
use uuid::Uuid;

use super::clip::ClipWriter;
use super::decode::{self, image_anim, DecodeError};
use super::model::{MediaInfo, Meme, MemeKind, VideoOptions};
use super::{chroma, clip_params_hash, LibraryPaths};
use crate::config::LibraryConfig;
use crate::imgops;

pub const THUMB_SIZE: u32 = 128;
pub const SOURCE_PREVIEW_SIZE: u32 = 320;
const TIMELINE_FRAMES: u32 = 8;
const TIMELINE_HEIGHT: u32 = 48;
/// Hard cap for GIF/WebP animations (they are usually short loops).
const MAX_ANIMATION_MS: u64 = 60_000;

#[derive(Debug)]
pub enum ImportJob {
    /// Add a new file. `template` carries pre-set triggers etc. (starter set, bundle import).
    AddFile {
        job: u64,
        path: PathBuf,
        template: Option<Meme>,
        delete_source: bool,
    },
    /// Rebuild the cache for an existing meme (settings changed / cache stale).
    Rebuild { job: u64, meme: Meme },
    /// Replace the media file of an existing meme, keeping its settings.
    ReplaceFile { job: u64, meme: Meme, path: PathBuf },
}

impl ImportJob {
    pub fn id(&self) -> u64 {
        match self {
            ImportJob::AddFile { job, .. }
            | ImportJob::Rebuild { job, .. }
            | ImportJob::ReplaceFile { job, .. } => *job,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ImportEvent {
    Started {
        job: u64,
        name: String,
        meme: Option<Uuid>,
    },
    Progress {
        job: u64,
        fraction: f32,
    },
    Done {
        job: u64,
        meme: Box<Meme>,
        new: bool,
    },
    Failed {
        job: u64,
        name: String,
        meme: Option<Uuid>,
        error: String,
    },
}

/// Handle owned by the UI.
pub struct Importer {
    tx: Sender<ImportJob>,
    pub events: Receiver<ImportEvent>,
    cancel: Arc<AtomicBool>,
    next_job: u64,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Importer {
    pub fn start(
        paths: LibraryPaths,
        cfg: Arc<parking_lot::RwLock<LibraryConfig>>,
        on_event: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded::<ImportJob>();
        let (etx, erx) = crossbeam_channel::unbounded::<ImportEvent>();
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        let worker = std::thread::Builder::new()
            .name("importer".into())
            .spawn(move || {
                let mut resizer = Resizer::new();
                for job in rx {
                    if c2.load(Ordering::Relaxed) {
                        break;
                    }
                    let cfg_now = cfg.read().clone();
                    let job_id = job.id();
                    let send = |ev: ImportEvent| {
                        let _ = etx.send(ev);
                        on_event();
                    };
                    let (name, meme_id) = match &job {
                        ImportJob::AddFile { path, template, .. } => (
                            template
                                .as_ref()
                                .map(|t| t.name.clone())
                                .unwrap_or_else(|| file_stem(path)),
                            None,
                        ),
                        ImportJob::Rebuild { meme, .. } | ImportJob::ReplaceFile { meme, .. } => {
                            (meme.name.clone(), Some(meme.id))
                        }
                    };
                    send(ImportEvent::Started {
                        job: job_id,
                        name: name.clone(),
                        meme: meme_id,
                    });
                    let mut progress = |f: f32| {
                        let _ = etx.send(ImportEvent::Progress {
                            job: job_id,
                            fraction: f.clamp(0.0, 1.0),
                        });
                        on_event();
                    };
                    let result = run_job(job, &paths, &cfg_now, &c2, &mut resizer, &mut progress);
                    match result {
                        Ok((meme, new)) => send(ImportEvent::Done {
                            job: job_id,
                            meme: Box::new(meme),
                            new,
                        }),
                        Err(e) => {
                            tracing::warn!("import of '{name}' failed: {e:#}");
                            send(ImportEvent::Failed {
                                job: job_id,
                                name,
                                meme: meme_id,
                                error: format!("{e:#}"),
                            })
                        }
                    }
                }
            })
            .ok();
        Self {
            tx,
            events: erx,
            cancel,
            next_job: 1,
            worker,
        }
    }

    fn next(&mut self) -> u64 {
        self.next_job += 1;
        self.next_job
    }

    pub fn add_file(&mut self, path: PathBuf, template: Option<Meme>, delete_source: bool) -> u64 {
        let job = self.next();
        let _ = self.tx.send(ImportJob::AddFile {
            job,
            path,
            template,
            delete_source,
        });
        job
    }

    pub fn rebuild(&mut self, meme: Meme) -> u64 {
        let job = self.next();
        let _ = self.tx.send(ImportJob::Rebuild { job, meme });
        job
    }

    pub fn replace_file(&mut self, meme: Meme, path: PathBuf) -> u64 {
        let job = self.next();
        let _ = self.tx.send(ImportJob::ReplaceFile { job, meme, path });
        job
    }

    /// Stop after the current job; pending jobs are dropped.
    pub fn shutdown(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        let (dead_tx, _) = crossbeam_channel::bounded(0);
        self.tx = dead_tx;
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

impl Drop for Importer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn file_stem(p: &Path) -> String {
    p.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("meme")
        .to_string()
}

fn run_job(
    job: ImportJob,
    paths: &LibraryPaths,
    cfg: &LibraryConfig,
    cancel: &AtomicBool,
    resizer: &mut Resizer,
    progress: &mut dyn FnMut(f32),
) -> anyhow::Result<(Meme, bool)> {
    match job {
        ImportJob::AddFile {
            path,
            template,
            delete_source,
            ..
        } => {
            let r = add_file(&path, template, paths, cfg, cancel, resizer, progress);
            if delete_source {
                let _ = std::fs::remove_file(&path);
            }
            r.map(|m| (m, true))
        }
        ImportJob::Rebuild { meme, .. } => {
            let mut m = meme;
            build_assets(&mut m, paths, cfg, cancel, resizer, progress)?;
            Ok((m, false))
        }
        ImportJob::ReplaceFile { meme, path, .. } => {
            let mut fresh = add_file(&path, None, paths, cfg, cancel, resizer, progress)?;
            // Keep identity & settings, take the new file + media info.
            let old_file = paths.file(&meme);
            let mut m = meme;
            m.file = std::mem::take(&mut fresh.file);
            m.kind = fresh.kind;
            m.file_hash = fresh.file_hash.clone();
            m.media = fresh.media.clone();
            m.video = if m.kind == MemeKind::Video {
                Some(fresh.video.clone().unwrap_or_default())
            } else {
                None
            };
            for (a, b) in [
                (paths.clip(fresh.id), paths.clip(m.id)),
                (paths.thumb(fresh.id), paths.thumb(m.id)),
                (paths.source_preview(fresh.id), paths.source_preview(m.id)),
                (paths.timeline(fresh.id), paths.timeline(m.id)),
            ] {
                let _ = std::fs::remove_file(&b);
                if a.exists() {
                    std::fs::rename(&a, &b)?;
                }
            }
            if old_file != paths.file(&m) {
                let _ = std::fs::remove_file(old_file);
            }
            Ok((m, false))
        }
    }
}

/// Copy a user file into the library and build its assets.
pub fn add_file(
    src: &Path,
    template: Option<Meme>,
    paths: &LibraryPaths,
    cfg: &LibraryConfig,
    cancel: &AtomicBool,
    resizer: &mut Resizer,
    progress: &mut dyn FnMut(f32),
) -> anyhow::Result<Meme> {
    let meta =
        std::fs::metadata(src).map_err(|e| anyhow::anyhow!("Не вдалося відкрити файл: {e}"))?;
    let max = cfg.max_import_mb * 1024 * 1024;
    if meta.len() > max {
        anyhow::bail!(
            "Файл завеликий: {} МБ (ліміт {} МБ, змінюється в налаштуваннях)",
            meta.len() / (1024 * 1024),
            cfg.max_import_mb
        );
    }
    let kind = decode::kind_from_ext(src)
        .ok_or_else(|| anyhow::anyhow!("Формат не підтримується, конвертуйте в MP4 або PNG/GIF"))?;
    let ext = decode::extension(src);
    let mut meme = template.unwrap_or_default();
    meme.id = if meme.id.is_nil() {
        Uuid::new_v4()
    } else {
        meme.id
    };
    if meme.name.is_empty() {
        meme.name = file_stem(src);
    }
    meme.kind = kind;
    meme.file = format!("{}.{}", meme.id, ext);
    let dest = paths.file(&meme);
    let id = meme.id;
    let tmp = dest.with_extension(format!("{ext}.tmp"));
    let res = (|| -> anyhow::Result<Meme> {
        std::fs::copy(src, &tmp)
            .map_err(|e| anyhow::anyhow!("Не вдалося скопіювати файл (диск заповнений?): {e}"))?;
        std::fs::rename(&tmp, &dest)?;
        meme.file_hash = hash_file(&dest)?;
        if kind == MemeKind::Video {
            let mut v = meme.video.clone().unwrap_or_default();
            v.speed = if v.speed > 0.0 { v.speed } else { 1.0 };
            meme.video = Some(v);
        }
        progress(0.05);
        build_assets(&mut meme, paths, cfg, cancel, resizer, progress)?;
        Ok(meme)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(&dest);
        for p in [
            paths.clip(id),
            paths.thumb(id),
            paths.source_preview(id),
            paths.timeline(id),
        ] {
            let _ = std::fs::remove_file(p);
        }
    }
    res
}

pub fn hash_file(p: &Path) -> anyhow::Result<String> {
    let mut h = blake3::Hasher::new();
    let mut f = std::fs::File::open(p)?;
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().to_hex().to_string())
}

/// Build clip + thumbnails for a meme whose file is already in the library.
pub fn build_assets(
    meme: &mut Meme,
    paths: &LibraryPaths,
    cfg: &LibraryConfig,
    cancel: &AtomicBool,
    resizer: &mut Resizer,
    progress: &mut dyn FnMut(f32),
) -> anyhow::Result<()> {
    let src = paths.file(meme);
    if !src.is_file() {
        anyhow::bail!("Файл мема відсутній");
    }
    let hash = clip_params_hash(meme, cfg);
    let clip_path = paths.clip(meme.id);
    let result = build_clip(
        &src,
        meme.kind,
        meme.video.as_ref(),
        cfg,
        &clip_path,
        hash,
        cancel,
        resizer,
        progress,
    )?;
    let mut media = result.media;
    if meme.kind == MemeKind::Animation && media.frame_count <= 1 {
        meme.kind = MemeKind::Image;
    }
    if meme.kind == MemeKind::Video {
        if let Some(v) = &mut meme.video {
            if v.trim_end_ms == 0 || v.trim_end_ms > media.source_duration_ms.max(1) {
                v.trim_end_ms = result.effective_end_ms;
            }
        }
    }
    media.width = media.width.max(1);
    meme.media = media;

    // Thumbnail from the processed first frame (shows chroma result).
    if let Some(first) = &result.first_processed {
        let (tw, th) = imgops::fit_within(first.width(), first.height(), THUMB_SIZE);
        let thumb = imgops::resize_rgba_image(resizer, first, tw, th)?;
        save_png_atomic(&thumb, &paths.thumb(meme.id))?;
    }
    if let Some(raw) = &result.first_raw {
        let (tw, th) = imgops::fit_within(raw.width(), raw.height(), SOURCE_PREVIEW_SIZE);
        let prev = imgops::resize_rgba_image(resizer, raw, tw, th)?;
        save_png_atomic(&prev, &paths.source_preview(meme.id))?;
    }
    if meme.kind == MemeKind::Video {
        if let Err(e) = build_timeline(
            &src,
            meme.media.source_duration_ms,
            &paths.timeline(meme.id),
            resizer,
        ) {
            tracing::warn!("timeline thumbnails failed: {e:#}");
        }
    }
    progress(1.0);
    Ok(())
}

fn save_png_atomic(img: &image::RgbaImage, path: &Path) -> anyhow::Result<()> {
    let tmp = path.with_extension("png.tmp");
    img.save_with_format(&tmp, image::ImageFormat::Png)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub struct ClipBuildResult {
    pub media: MediaInfo,
    pub first_processed: Option<image::RgbaImage>,
    pub first_raw: Option<image::RgbaImage>,
    /// Source time (ms) where the clip ends (after trim and length cap).
    pub effective_end_ms: u64,
}

/// Collects frames: fps limiting, scaling, chroma, writing.
struct FrameCollector<'a> {
    writer: Option<ClipWriter>,
    clip_path: &'a Path,
    params_hash: u64,
    max_side: u32,
    min_interval_ms: u64,
    last_kept_pts: Option<u64>,
    chroma: Option<super::model::ChromaKey>,
    size: Option<(u32, u32)>,
    scaled: Vec<u8>,
    first_processed: Option<image::RgbaImage>,
    first_raw: Option<image::RgbaImage>,
    error: Option<anyhow::Error>,
    last_pts: u64,
}

impl FrameCollector<'_> {
    fn push(&mut self, resizer: &mut Resizer, pts: u64, rgba: &[u8], w: u32, h: u32) -> bool {
        if let Some(last) = self.last_kept_pts {
            if pts < last + self.min_interval_ms {
                return true; // drop frame (fps limit)
            }
        }
        let (tw, th) = *self
            .size
            .get_or_insert_with(|| imgops::fit_within(w, h, self.max_side));
        if self.writer.is_none() {
            match ClipWriter::create(self.clip_path, tw, th, self.params_hash) {
                Ok(wr) => self.writer = Some(wr),
                Err(e) => {
                    self.error = Some(e.into());
                    return false;
                }
            }
        }
        self.scaled.resize((tw * th * 4) as usize, 0);
        if (w, h) == (tw, th) {
            self.scaled.copy_from_slice(&rgba[..(tw * th * 4) as usize]);
        } else if let Err(e) = imgops::resize(
            resizer,
            rgba,
            w,
            h,
            &mut self.scaled,
            tw,
            th,
            4,
            None,
            false,
        ) {
            self.error = Some(e);
            return false;
        }
        if self.first_raw.is_none() {
            self.first_raw = image::RgbaImage::from_raw(tw, th, self.scaled.clone());
        }
        if let Some(k) = &self.chroma {
            chroma::apply(&mut self.scaled, k);
        }
        if self.first_processed.is_none() {
            self.first_processed = image::RgbaImage::from_raw(tw, th, self.scaled.clone());
        }
        let rel = pts.min(u32::MAX as u64) as u32;
        if let Some(wr) = &mut self.writer {
            if let Err(e) = wr.push(&self.scaled, rel) {
                self.error = Some(e.into());
                return false;
            }
        }
        self.last_kept_pts = Some(pts);
        self.last_pts = pts;
        true
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_clip(
    src: &Path,
    kind: MemeKind,
    video: Option<&VideoOptions>,
    cfg: &LibraryConfig,
    clip_path: &Path,
    params_hash: u64,
    cancel: &AtomicBool,
    resizer: &mut Resizer,
    progress: &mut dyn FnMut(f32),
) -> anyhow::Result<ClipBuildResult> {
    let mut col = FrameCollector {
        writer: None,
        clip_path,
        params_hash,
        max_side: cfg.max_clip_side_px,
        min_interval_ms: (1000 / cfg.max_clip_fps.max(1)) as u64,
        last_kept_pts: None,
        chroma: video.and_then(|v| v.chroma_key.clone()),
        size: None,
        scaled: Vec::new(),
        first_processed: None,
        first_raw: None,
        error: None,
        last_pts: 0,
    };
    // Tolerance so jittery 30 fps sources → 15 fps keep every other frame.
    col.min_interval_ms = col.min_interval_ms * 85 / 100;
    let max_ms = cfg.max_clip_seconds as u64 * 1000;
    let (duration_ms, source_duration_ms, effective_end_ms) = match kind {
        MemeKind::Image | MemeKind::Animation => {
            let (dur, _n) = image_anim::for_each_frame(src, &mut |pts, img| {
                if cancel.load(Ordering::Relaxed) || pts >= MAX_ANIMATION_MS {
                    return false;
                }
                col.push(resizer, pts, img.as_raw(), img.width(), img.height())
            })
            .map_err(|e| anyhow::anyhow!("{e}"))?;
            let d = dur.min(MAX_ANIMATION_MS);
            (d, dur, d)
        }
        MemeKind::Video => {
            let dec = decode::system_decoder().ok_or_else(|| {
                anyhow::anyhow!(
                    "{}",
                    DecodeError::Unsupported("немає системного декодера відео".into())
                )
            })?;
            let meta = dec.probe(src).map_err(|e| anyhow::anyhow!("{e}"))?;
            let v = video.cloned().unwrap_or_default();
            let start = v.trim_start_ms.min(meta.duration_ms.saturating_sub(100));
            let mut end = if v.trim_end_ms > start {
                v.trim_end_ms
            } else {
                meta.duration_ms
            };
            if meta.duration_ms > 0 {
                end = end.min(meta.duration_ms);
            }
            end = end.min(start + max_ms);
            if end <= start {
                end = start + max_ms;
            }
            let span = (end - start).max(1) as f32;
            let mut frames_seen = 0u32;
            dec.decode(src, start, Some(end), &mut |pts, rgba, w, h| {
                if cancel.load(Ordering::Relaxed) {
                    return false;
                }
                frames_seen += 1;
                if frames_seen.is_multiple_of(5) {
                    progress(0.05 + 0.9 * ((pts.saturating_sub(start)) as f32 / span));
                }
                col.push(resizer, pts.saturating_sub(start), rgba, w, h)
            })
            .map_err(|e| anyhow::anyhow!("{e}"))?;
            let clip_dur = (col.last_pts + col.min_interval_ms.max(33)).min(end - start);
            (clip_dur.max(1), meta.duration_ms, end)
        }
    };
    if cancel.load(Ordering::Relaxed) {
        anyhow::bail!("{}", DecodeError::Cancelled);
    }
    if let Some(e) = col.error.take() {
        return Err(e);
    }
    let writer = col
        .writer
        .take()
        .ok_or_else(|| anyhow::anyhow!("Файл не містить жодного кадру"))?;
    let frame_count = writer.frame_count() as u32;
    let header = writer.finish(duration_ms)?;
    let (w, h) = col.size.unwrap_or((1, 1));
    Ok(ClipBuildResult {
        media: MediaInfo {
            width: w,
            height: h,
            has_alpha: header.has_alpha,
            clip_duration_ms: if frame_count > 1 {
                header.duration_ms
            } else {
                0
            },
            source_duration_ms,
            frame_count,
        },
        first_processed: col.first_processed,
        first_raw: col.first_raw,
        effective_end_ms,
    })
}

/// Horizontal strip of frames sampled across the whole source video.
fn build_timeline(
    src: &Path,
    duration_ms: u64,
    out: &Path,
    resizer: &mut Resizer,
) -> anyhow::Result<()> {
    let dec = decode::system_decoder().ok_or_else(|| anyhow::anyhow!("no decoder"))?;
    if duration_ms == 0 {
        return Ok(());
    }
    let mut tiles: Vec<image::RgbaImage> = Vec::new();
    for i in 0..TIMELINE_FRAMES {
        let t = duration_ms * i as u64 / TIMELINE_FRAMES as u64;
        let mut got: Option<image::RgbaImage> = None;
        let _ = dec.decode(src, t, Some(t + 2000), &mut |_, rgba, w, h| {
            let tw = ((w as f32 / h.max(1) as f32) * TIMELINE_HEIGHT as f32)
                .round()
                .max(1.0) as u32;
            let mut buf = vec![0u8; (tw * TIMELINE_HEIGHT * 4) as usize];
            if imgops::resize(
                resizer,
                rgba,
                w,
                h,
                &mut buf,
                tw,
                TIMELINE_HEIGHT,
                4,
                None,
                true,
            )
            .is_ok()
            {
                got = image::RgbaImage::from_raw(tw, TIMELINE_HEIGHT, buf);
            }
            false
        });
        if let Some(t) = got {
            tiles.push(t);
        }
    }
    if tiles.is_empty() {
        return Ok(());
    }
    let tw = tiles[0].width();
    let mut strip = image::RgbaImage::new(tw * tiles.len() as u32, TIMELINE_HEIGHT);
    for (i, t) in tiles.iter().enumerate() {
        image::imageops::overlay(&mut strip, t, (i as u32 * tw) as i64, 0);
    }
    save_png_atomic(&strip, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memes::clip::ClipReader;
    use crate::memes::model::ChromaKey;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba, RgbaImage};

    fn no_progress() -> impl FnMut(f32) {
        |_| {}
    }

    #[test]
    fn imports_png_with_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let paths = LibraryPaths::new(&dir.path().join("lib"));
        paths.ensure().unwrap();
        let src = dir.path().join("cat.png");
        RgbaImage::from_pixel(1000, 500, Rgba([10, 200, 30, 255]))
            .save(&src)
            .unwrap();
        let cancel = AtomicBool::new(false);
        let m = add_file(
            &src,
            None,
            &paths,
            &LibraryConfig::default(),
            &cancel,
            &mut Resizer::new(),
            &mut no_progress(),
        )
        .unwrap();
        assert_eq!(m.name, "cat");
        assert_eq!(m.kind, MemeKind::Image);
        assert_eq!((m.media.width, m.media.height), (480, 240));
        assert_eq!(m.media.frame_count, 1);
        assert!(paths.file(&m).exists());
        assert!(paths.thumb(m.id).exists());
        assert!(src.exists(), "original must stay untouched");
        let r = ClipReader::open(&paths.clip(m.id)).unwrap();
        assert_eq!(
            r.header.params_hash,
            clip_params_hash(&m, &LibraryConfig::default())
        );
    }

    #[test]
    fn imports_gif_limits_fps() {
        let dir = tempfile::tempdir().unwrap();
        let paths = LibraryPaths::new(&dir.path().join("lib"));
        paths.ensure().unwrap();
        let src = dir.path().join("anim.gif");
        {
            let mut enc = GifEncoder::new(std::fs::File::create(&src).unwrap());
            for i in 0..30u8 {
                let img = RgbaImage::from_pixel(20, 20, Rgba([i * 8, 0, 0, 255]));
                // 30 fps-ish (gif delays are in 10ms units → 30ms)
                enc.encode_frame(Frame::from_parts(
                    img,
                    0,
                    0,
                    Delay::from_numer_denom_ms(30, 1),
                ))
                .unwrap();
            }
        }
        let cancel = AtomicBool::new(false);
        let cfg = LibraryConfig {
            max_clip_fps: 15,
            ..Default::default()
        };
        let m = add_file(
            &src,
            None,
            &paths,
            &cfg,
            &cancel,
            &mut Resizer::new(),
            &mut no_progress(),
        )
        .unwrap();
        assert_eq!(m.kind, MemeKind::Animation);
        assert!(
            m.media.frame_count < 30 && m.media.frame_count >= 13,
            "{}",
            m.media.frame_count
        );
        assert_eq!(m.media.clip_duration_ms, 900);
    }

    #[test]
    fn chroma_key_applied_in_cache() {
        let dir = tempfile::tempdir().unwrap();
        let paths = LibraryPaths::new(&dir.path().join("lib"));
        paths.ensure().unwrap();
        let src = dir.path().join("g.png");
        let mut img = RgbaImage::from_pixel(10, 10, Rgba([0, 255, 0, 255]));
        img.put_pixel(5, 5, Rgba([255, 0, 0, 255]));
        img.save(&src).unwrap();
        let template = Meme {
            video: Some(VideoOptions {
                chroma_key: Some(ChromaKey {
                    color: [0, 255, 0],
                    tolerance: 0.3,
                    softness: 0.05,
                }),
                ..Default::default()
            }),
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let m = add_file(
            &src,
            Some(template),
            &paths,
            &LibraryConfig::default(),
            &cancel,
            &mut Resizer::new(),
            &mut no_progress(),
        )
        .unwrap();
        assert!(m.media.has_alpha);
        let mut r = ClipReader::open(&paths.clip(m.id)).unwrap();
        let mut buf = Vec::new();
        r.read_frame(0, &mut buf).unwrap();
        assert_eq!(buf[3], 0);
        assert_eq!(buf[(5 * 10 + 5) * 4 + 3], 255);
    }

    #[test]
    fn rejects_too_large_and_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let paths = LibraryPaths::new(&dir.path().join("lib"));
        paths.ensure().unwrap();
        let src = dir.path().join("big.png");
        std::fs::write(&src, vec![0u8; 2 * 1024 * 1024]).unwrap();
        let cfg = LibraryConfig {
            max_import_mb: 1,
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let e = add_file(
            &src,
            None,
            &paths,
            &cfg,
            &cancel,
            &mut Resizer::new(),
            &mut no_progress(),
        )
        .unwrap_err();
        assert!(e.to_string().contains("завеликий"));
        let txt = dir.path().join("a.txt");
        std::fs::write(&txt, b"x").unwrap();
        assert!(add_file(
            &txt,
            None,
            &paths,
            &cfg,
            &cancel,
            &mut Resizer::new(),
            &mut no_progress()
        )
        .is_err());
    }

    #[test]
    fn broken_file_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let paths = LibraryPaths::new(&dir.path().join("lib"));
        paths.ensure().unwrap();
        let src = dir.path().join("broken.png");
        std::fs::write(&src, b"definitely not png").unwrap();
        let cancel = AtomicBool::new(false);
        assert!(add_file(
            &src,
            None,
            &paths,
            &LibraryConfig::default(),
            &cancel,
            &mut Resizer::new(),
            &mut no_progress()
        )
        .is_err());
        assert_eq!(std::fs::read_dir(&paths.files).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(&paths.cache).unwrap().count(), 0);
    }
}
