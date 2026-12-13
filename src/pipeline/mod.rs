//! Thread orchestration: capture → (inference) → compositor → sinks.
//!
//! * capture thread: camera/file → `Shared::latest` (newest frame only, old ones dropped)
//! * inference thread (`detect::runner`): `latest` → `Shared::detection` at `rate_hz`
//! * compositor thread: `latest` + selector → composited frame → preview / softcam

pub mod bench;
pub mod capture;
pub mod compositor;
pub mod sinks;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_swap::{ArcSwap, ArcSwapOption};
use crossbeam_channel::{Receiver, Sender};
use fast_image_resize::Resizer;
use parking_lot::Mutex;
use uuid::Uuid;

use crate::config::{Config, Corner};
use crate::detect::DetectionState;
use crate::frame::{FramePool, PooledFrame, RgbFrame};
use crate::imgops;
use crate::memes::LibrarySnapshot;
use crate::selector::{ManualChoice, Selection, SelectionSource, Selector, SelectorInput};
use crate::stats::{FpsCounter, Stats};
use capture::{CameraSource, CaptureError, FileSource};
use compositor::{blend_rgba, placement, MemePlayer, Placement, PlayerParams};
use sinks::VideoSink;

#[derive(Clone, Debug, PartialEq)]
pub enum CameraStatus {
    Starting,
    Live(String),
    File(String),
    NoCamera,
    Busy(String),
    Disconnected(String),
    Error(String),
}

impl CameraStatus {
    pub fn is_live(&self) -> bool {
        matches!(self, CameraStatus::Live(_) | CameraStatus::File(_))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputSource {
    Camera(String),
    File(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub enum VirtualCamOutput {
    NotSupported,
    Active,
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OnAir {
    pub meme: Option<Uuid>,
    pub source: Option<SelectionSource>,
    pub manual: ManualChoice,
}

pub enum SelectorCmd {
    Manual(ManualChoice),
    Test(Uuid),
}

pub enum CaptureCmd {
    Use(InputSource),
    Retry,
}

type RepaintFn = Arc<dyn Fn() + Send + Sync>;

/// State shared between pipeline threads and the UI.
pub struct Shared {
    pub latest: ArcSwapOption<PooledFrame>,
    pub detection: ArcSwap<DetectionState>,
    pub library: ArcSwap<LibrarySnapshot>,
    pub config: ArcSwap<Config>,
    pub camera_status: Mutex<CameraStatus>,
    pub on_air: Mutex<OnAir>,
    pub preview: Mutex<Option<Arc<RgbFrame>>>,
    pub preview_seq: AtomicU64,
    pub preview_wanted: AtomicBool,
    pub virtual_cam: Mutex<VirtualCamOutput>,
    pub stats: Stats,
    pub running: AtomicBool,
    pub assets_dir: PathBuf,
    repaint: Mutex<Option<RepaintFn>>,
}

impl Shared {
    pub fn new(config: Config, library: LibrarySnapshot, assets_dir: PathBuf) -> Arc<Shared> {
        Arc::new(Shared {
            latest: ArcSwapOption::empty(),
            detection: ArcSwap::from_pointee(DetectionState::default()),
            library: ArcSwap::from_pointee(library),
            config: ArcSwap::from_pointee(config),
            camera_status: Mutex::new(CameraStatus::Starting),
            on_air: Mutex::new(OnAir::default()),
            preview: Mutex::new(None),
            preview_seq: AtomicU64::new(0),
            preview_wanted: AtomicBool::new(true),
            virtual_cam: Mutex::new(VirtualCamOutput::NotSupported),
            stats: Stats::default(),
            running: AtomicBool::new(true),
            assets_dir,
            repaint: Mutex::new(None),
        })
    }

    pub fn set_repaint(&self, f: RepaintFn) {
        *self.repaint.lock() = Some(f);
    }

    pub fn request_repaint(&self) {
        if let Some(f) = self.repaint.lock().clone() {
            f();
        }
    }

    pub fn running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }
}

pub struct Pipeline {
    pub shared: Arc<Shared>,
    selector_tx: Sender<SelectorCmd>,
    capture_tx: Sender<CaptureCmd>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Pipeline {
    pub fn start(shared: Arc<Shared>, input: InputSource) -> anyhow::Result<Pipeline> {
        let (selector_tx, selector_rx) = crossbeam_channel::unbounded();
        let (capture_tx, capture_rx) = crossbeam_channel::unbounded();
        let mut threads = Vec::new();
        let s = shared.clone();
        threads.push(
            std::thread::Builder::new()
                .name("capture".into())
                .spawn(move || capture_loop(s, capture_rx, input))?,
        );
        let s = shared.clone();
        threads.push(
            std::thread::Builder::new()
                .name("inference".into())
                .spawn(move || crate::detect::runner::run(s))?,
        );
        let s = shared.clone();
        threads.push(
            std::thread::Builder::new()
                .name("compositor".into())
                .spawn(move || compositor_loop(s, selector_rx))?,
        );
        Ok(Pipeline {
            shared,
            selector_tx,
            capture_tx,
            threads,
        })
    }

    pub fn set_manual(&self, c: ManualChoice) {
        let _ = self.selector_tx.send(SelectorCmd::Manual(c));
        self.shared.on_air.lock().manual = c;
    }

    pub fn test_meme(&self, id: Uuid) {
        let _ = self.selector_tx.send(SelectorCmd::Test(id));
    }

    pub fn use_input(&self, input: InputSource) {
        let _ = self.capture_tx.send(CaptureCmd::Use(input));
    }

    pub fn retry_camera(&self) {
        let _ = self.capture_tx.send(CaptureCmd::Retry);
    }

    pub fn stop(&mut self) {
        self.shared.running.store(false, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        self.stop();
    }
}

const RECONNECT_INTERVAL: Duration = Duration::from_secs(2);

fn open_input(input: &InputSource, cfg: &Config) -> Result<Box<dyn CameraSource>, CaptureError> {
    match input {
        InputSource::Camera(name) => {
            capture::open_camera(name, cfg.output_width, cfg.output_height, cfg.output_fps)
        }
        InputSource::File(p) => FileSource::open(p, 1280)
            .map(|s| Box::new(s) as Box<dyn CameraSource>)
            .map_err(|e| CaptureError::Other(format!("{e:#}"))),
    }
}

fn capture_loop(shared: Arc<Shared>, rx: Receiver<CaptureCmd>, mut input: InputSource) {
    let pool = FramePool::new(4);
    let mut source: Option<Box<dyn CameraSource>> = None;
    let mut next_attempt = Instant::now();
    let mut seq = 0u64;
    while shared.running() {
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                CaptureCmd::Use(i) => input = i,
                CaptureCmd::Retry => {}
            }
            source = None;
            next_attempt = Instant::now();
        }
        let Some(src) = source.as_mut() else {
            if Instant::now() < next_attempt {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            let cfg = shared.config.load_full();
            match open_input(&input, &cfg) {
                Ok(s) => {
                    let status = match &input {
                        InputSource::Camera(_) => CameraStatus::Live(s.name()),
                        InputSource::File(_) => CameraStatus::File(s.name()),
                    };
                    tracing::info!("input opened: {status:?}");
                    *shared.camera_status.lock() = status;
                    source = Some(s);
                }
                Err(e) => {
                    let prev_live = shared.camera_status.lock().is_live();
                    let status = match e {
                        CaptureError::NotFound => CameraStatus::NoCamera,
                        CaptureError::Busy(m) => CameraStatus::Busy(m),
                        CaptureError::Disconnected(m) if prev_live => CameraStatus::Disconnected(m),
                        other => {
                            if prev_live {
                                CameraStatus::Disconnected(other.to_string())
                            } else {
                                CameraStatus::Error(other.to_string())
                            }
                        }
                    };
                    let mut cur = shared.camera_status.lock();
                    if *cur != status {
                        tracing::warn!("input unavailable: {status:?}");
                        // Keep "disconnected" while retrying so the UI/output keeps the banner.
                        if !matches!(*cur, CameraStatus::Disconnected(_))
                            || matches!(status, CameraStatus::Busy(_))
                        {
                            *cur = status;
                        }
                    }
                    next_attempt = Instant::now() + RECONNECT_INTERVAL;
                }
            }
            continue;
        };
        let mut frame = RgbFrame {
            width: 0,
            height: 0,
            data: pool.take(0),
        };
        let t = Instant::now();
        match src.read(&mut frame) {
            Ok(()) => {
                shared.stats.record("capture", t.elapsed());
                seq += 1;
                shared.latest.store(Some(Arc::new(pool.wrap(frame, seq))));
            }
            Err(e) => {
                tracing::warn!("capture error: {e}");
                *shared.camera_status.lock() = CameraStatus::Disconnected(e.to_string());
                source = None;
                next_attempt = Instant::now() + RECONNECT_INTERVAL;
            }
        }
    }
}

/// Placeholder images drawn when there is no camera picture.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Placeholder {
    Starting,
    NoCamera,
}

pub struct CompositorState {
    resizer: Resizer,
    out: RgbFrame,
    base: RgbFrame,
    base_seq: u64,
    has_base: bool,
    assets_dir: PathBuf,
    placeholder_cache: Option<(Placeholder, u32, u32, RgbFrame)>,
    banner_src: Option<image::RgbaImage>,
    banner_cache: Option<(u32, image::RgbaImage)>,
    player: Option<MemePlayer>,
    fading: Option<(MemePlayer, Instant, Placement)>,
    current_placement: Option<Placement>,
    failed: HashSet<(Uuid, u64)>,
}

fn load_png(path: &Path) -> Option<image::RgbaImage> {
    image::open(path).ok().map(|i| i.to_rgba8())
}

impl CompositorState {
    pub fn new(assets_dir: &Path) -> Self {
        Self {
            resizer: Resizer::new(),
            out: RgbFrame::default(),
            base: RgbFrame::default(),
            base_seq: 0,
            has_base: false,
            assets_dir: assets_dir.to_path_buf(),
            placeholder_cache: None,
            banner_src: load_png(&assets_dir.join("ui/camera_lost.png")),
            banner_cache: None,
            player: None,
            fading: None,
            current_placement: None,
            failed: HashSet::new(),
        }
    }

    fn draw_placeholder(&mut self, which: Placeholder, w: u32, h: u32) {
        let cached = matches!(&self.placeholder_cache, Some((p, cw, ch, _)) if *p == which && *cw == w && *ch == h);
        if !cached {
            let file = match which {
                Placeholder::Starting => "ui/starting.png",
                Placeholder::NoCamera => "ui/no_camera.png",
            };
            let mut frame = RgbFrame::filled(w, h, [32, 32, 40]);
            if let Some(img) = load_png(&self.assets_dir.join(file)) {
                let crop = imgops::cover_crop(img.width(), img.height(), w, h);
                let mut rgba = vec![0u8; (w * h * 4) as usize];
                if imgops::resize(
                    &mut self.resizer,
                    img.as_raw(),
                    img.width(),
                    img.height(),
                    &mut rgba,
                    w,
                    h,
                    4,
                    Some(crop),
                    false,
                )
                .is_ok()
                {
                    blend_rgba(&mut frame, &rgba, w, h, 0, 0, 1.0);
                }
            }
            self.placeholder_cache = Some((which, w, h, frame));
        }
        if let Some((_, _, _, f)) = &self.placeholder_cache {
            self.out.data.copy_from_slice(&f.data);
        }
    }

    fn draw_banner(&mut self, w: u32) {
        let Some(src) = &self.banner_src else { return };
        let bw = (w as f32 * 0.6) as u32;
        if self
            .banner_cache
            .as_ref()
            .map(|(cw, _)| *cw != w)
            .unwrap_or(true)
        {
            let bh = ((src.height() as f32 / src.width() as f32) * bw as f32).max(1.0) as u32;
            if let Ok(img) = imgops::resize_rgba_image(&mut self.resizer, src, bw, bh) {
                self.banner_cache = Some((w, img));
            }
        }
        if let Some((_, img)) = &self.banner_cache {
            let x = ((w - img.width()) / 2) as i32;
            let y = (self.out.height as f32 * 0.04) as i32;
            blend_rgba(
                &mut self.out,
                img.as_raw(),
                img.width(),
                img.height(),
                x,
                y,
                0.92,
            );
        }
    }

    /// Compose one output frame.
    pub fn render(
        &mut self,
        cam: Option<&PooledFrame>,
        status: &CameraStatus,
        cfg: &Config,
        lib: &LibrarySnapshot,
        sel: &Selection,
        now: Instant,
    ) -> &RgbFrame {
        let (w, h) = (cfg.output_width, cfg.output_height);
        self.out.reshape(w, h);
        if let Some(f) = cam {
            if f.seq != self.base_seq || self.base.width != w || self.base.height != h {
                self.base.reshape(w, h);
                let src = &f.frame;
                if src.width > 0 && src.height > 0 {
                    let crop = imgops::cover_crop(src.width, src.height, w, h);
                    if let Err(e) = imgops::resize(
                        &mut self.resizer,
                        &src.data,
                        src.width,
                        src.height,
                        &mut self.base.data,
                        w,
                        h,
                        3,
                        Some(crop),
                        true,
                    ) {
                        tracing::warn!("camera frame resize failed: {e}");
                    } else {
                        self.base_seq = f.seq;
                        self.has_base = true;
                    }
                }
            }
        }
        if self.has_base && self.base.width == w && self.base.height == h {
            self.out.data.copy_from_slice(&self.base.data);
            if !status.is_live() && !matches!(status, CameraStatus::Starting) {
                self.draw_banner(w);
            }
        } else {
            let which = if matches!(status, CameraStatus::Starting) {
                Placeholder::Starting
            } else {
                Placeholder::NoCamera
            };
            self.draw_placeholder(which, w, h);
        }

        self.update_players(cfg, lib, sel, now);
        let fade = Duration::from_millis(cfg.overlay.fade_ms);
        if let Some((p, since, pl)) = &mut self.fading {
            let t = now.saturating_duration_since(*since);
            if t >= fade || fade.is_zero() {
                self.fading = None;
            } else {
                let alpha = 1.0 - t.as_secs_f32() / fade.as_secs_f32();
                if let Some(fr) = p.frame(now) {
                    let pad = fr.pad as i32;
                    blend_rgba(
                        &mut self.out,
                        &fr.rgba,
                        fr.w,
                        fr.h,
                        pl.x - pad,
                        pl.y - pad,
                        alpha,
                    );
                }
            }
        }
        if let (Some(p), Some(pl)) = (&mut self.player, self.current_placement) {
            let t = now.saturating_duration_since(p.started());
            let alpha = if fade.is_zero() {
                1.0
            } else {
                (t.as_secs_f32() / fade.as_secs_f32()).min(1.0)
            };
            if let Some(fr) = p.frame(now) {
                let pad = fr.pad as i32;
                blend_rgba(
                    &mut self.out,
                    &fr.rgba,
                    fr.w,
                    fr.h,
                    pl.x - pad,
                    pl.y - pad,
                    alpha,
                );
            }
        }
        if cfg.mirror_output {
            self.out.mirror();
        }
        &self.out
    }

    fn update_players(
        &mut self,
        cfg: &Config,
        lib: &LibrarySnapshot,
        sel: &Selection,
        now: Instant,
    ) {
        let Some(meme) = sel.meme.and_then(|id| lib.get(id)) else {
            if let (Some(old), Some(pl)) = (self.player.take(), self.current_placement.take()) {
                self.fading = Some((old, now, pl));
            }
            return;
        };
        let (corner, size, margin): (Corner, f32, f32) = match &meme.overlay {
            Some(o) => (o.corner, o.size_pct, o.margin_pct),
            None => (
                cfg.overlay.corner,
                cfg.overlay.size_pct,
                cfg.overlay.margin_pct,
            ),
        };
        let pl = placement(
            cfg.output_width,
            cfg.output_height,
            meme.media.width.max(1),
            meme.media.height.max(1),
            corner,
            size,
            margin,
        );
        let same_meme = self
            .player
            .as_ref()
            .map(|p| p.meme_id == meme.id)
            .unwrap_or(false);
        let same_gen = self
            .player
            .as_ref()
            .map(|p| p.generation == sel.generation)
            .unwrap_or(false);
        let target_ok = self
            .player
            .as_ref()
            .map(|p| {
                p.target == (pl.w, pl.h) && p.decorated == (cfg.overlay.video_frame && !p.has_alpha)
            })
            .unwrap_or(false);
        if same_meme
            && same_gen
            && target_ok
            && !self.player.as_ref().map(|p| p.failed()).unwrap_or(false)
        {
            self.current_placement = Some(pl);
            return;
        }
        if self.failed.contains(&(meme.id, sel.generation)) {
            return;
        }
        let started = if same_meme && same_gen {
            self.player.as_ref().map(|p| p.started()).unwrap_or(now)
        } else {
            now
        };
        if !same_meme {
            if let (Some(old), Some(old_pl)) = (self.player.take(), self.current_placement) {
                self.fading = Some((old, now, old_pl));
            }
        }
        let params = PlayerParams {
            meme_id: meme.id,
            generation: sel.generation,
            clip_path: lib.clip_path(meme.id),
            target: (pl.w, pl.h),
            decorate_opaque: cfg.overlay.video_frame,
            speed: meme.speed(),
            looping: sel.looping,
            started,
        };
        match MemePlayer::open(params) {
            Ok(p) => {
                self.player = Some(p);
                self.current_placement = Some(pl);
            }
            Err(e) => {
                tracing::warn!("cannot play meme '{}': {e:#}", meme.name);
                self.failed.insert((meme.id, sel.generation));
                self.player = None;
                self.current_placement = None;
            }
        }
    }
}

fn compositor_loop(shared: Arc<Shared>, rx: Receiver<SelectorCmd>) {
    let mut sinks: Vec<Box<dyn VideoSink>> =
        vec![Box::new(sinks::preview::PreviewSink::new(shared.clone()))];
    #[cfg(windows)]
    let mut softcam_size: Option<(u32, u32)> = None;
    let mut state = CompositorState::new(&shared.assets_dir);
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(7);
    let mut selector = Selector::new(seed);
    let epoch = Instant::now();
    let mut next = Instant::now();
    let mut fps = FpsCounter::default();
    while shared.running() {
        let cfg = shared.config.load_full();

        #[cfg(windows)]
        {
            let size = (cfg.output_width, cfg.output_height);
            if softcam_size != Some(size) {
                sinks.retain(|s| s.name() != "softcam");
                match sinks::softcam::SoftcamSink::open(size.0, size.1) {
                    Ok(s) => {
                        sinks.push(Box::new(s));
                        *shared.virtual_cam.lock() = VirtualCamOutput::Active;
                    }
                    Err(e) => {
                        tracing::warn!("virtual camera unavailable: {e:#}");
                        *shared.virtual_cam.lock() = VirtualCamOutput::Failed(format!("{e:#}"));
                    }
                }
                softcam_size = Some(size);
            }
        }

        let now = Instant::now();
        let now_ms = now.duration_since(epoch).as_millis() as u64;
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                SelectorCmd::Manual(c) => selector.set_manual(c),
                SelectorCmd::Test(id) => selector.test(id, now_ms),
            }
        }
        let lib = shared.library.load_full();
        let det = shared.detection.load_full();
        let sel = selector.tick(&SelectorInput {
            now_ms,
            detection: &det,
            memes: &lib.memes,
            unavailable: &lib.unavailable,
            min_display_ms: cfg.detection.min_display_ms,
            show_on_neutral: cfg.overlay.show_on_neutral,
            preferred: &lib.preferred,
        });
        {
            let mut oa = shared.on_air.lock();
            oa.meme = sel.meme;
            oa.source = sel.source;
            oa.manual = selector.manual();
        }
        let cam = shared.latest.load_full();
        let status = shared.camera_status.lock().clone();
        let t = Instant::now();
        let frame = state.render(cam.as_deref(), &status, &cfg, &lib, &sel, now);
        shared.stats.record("compose", t.elapsed());
        if let Some(c) = &cam {
            shared
                .stats
                .record("latency_cam_to_out", c.captured_at.elapsed());
        }
        for s in sinks.iter_mut() {
            let t = Instant::now();
            s.send(frame);
            let stage = if s.name() == "softcam" {
                "sink_softcam"
            } else {
                "sink_preview"
            };
            shared.stats.record(stage, t.elapsed());
        }
        shared.stats.set_out_fps(fps.tick());
        shared.stats.maybe_log();

        let interval = Duration::from_secs_f64(1.0 / cfg.output_fps.max(1) as f64);
        next += interval;
        let after = Instant::now();
        if next <= after {
            next = after;
        } else {
            std::thread::sleep(next - after);
        }
    }
}
