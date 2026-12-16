//! Frame sources: real cameras (nokhwa) and files (`--input` / tests).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fast_image_resize::Resizer;
use thiserror::Error;

use crate::frame::RgbFrame;
use crate::imgops;
use crate::memes::decode::{self, image_anim};

#[derive(Debug, Error, Clone, PartialEq)]
pub enum CaptureError {
    #[error("камеру не знайдено")]
    NotFound,
    #[error("камера зайнята іншою програмою: {0}")]
    Busy(String),
    #[error("камеру відключено: {0}")]
    Disconnected(String),
    #[error("{0}")]
    Other(String),
}

/// A blocking source of RGB frames.
pub trait CameraSource {
    fn name(&self) -> String;
    /// Block until the next frame is available and write it into `out`.
    fn read(&mut self, out: &mut RgbFrame) -> Result<(), CaptureError>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct CameraDevice {
    pub index: u32,
    pub name: String,
}

/// Enumerate cameras. Cheap enough to call on demand from the UI.
pub fn list_cameras() -> Vec<CameraDevice> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        match nokhwa::query(nokhwa::utils::ApiBackend::Auto) {
            Ok(list) => list
                .into_iter()
                .enumerate()
                .map(|(i, c)| CameraDevice {
                    index: match c.index() {
                        nokhwa::utils::CameraIndex::Index(n) => *n,
                        _ => i as u32,
                    },
                    name: c.human_name(),
                })
                .collect(),
            Err(e) => {
                tracing::warn!("camera enumeration failed: {e}");
                Vec::new()
            }
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Vec::new()
    }
}

/// Open the camera named `device` (empty = first available).
pub fn open_camera(
    device: &str,
    width: u32,
    height: u32,
    fps: u32,
) -> Result<Box<dyn CameraSource>, CaptureError> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let devices = list_cameras();
        if devices.is_empty() {
            return Err(CaptureError::NotFound);
        }
        let dev = devices
            .iter()
            .find(|d| !device.is_empty() && d.name == device)
            .unwrap_or(&devices[0])
            .clone();
        nokhwa_source::NokhwaSource::open(dev, width, height, fps)
            .map(|s| Box::new(s) as Box<dyn CameraSource>)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (device, width, height, fps);
        Err(CaptureError::NotFound)
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod nokhwa_source {
    use nokhwa::pixel_format::RgbFormat;
    use nokhwa::utils::{
        CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution,
    };
    use nokhwa::{Camera, NokhwaError};

    use super::*;

    pub struct NokhwaSource {
        cam: Camera,
        name: String,
    }

    fn classify(e: NokhwaError) -> CaptureError {
        let msg = e.to_string();
        let lower = msg.to_lowercase();
        if lower.contains("busy")
            || lower.contains("in use")
            || lower.contains("access")
            || lower.contains("0xc00d3704")
        {
            CaptureError::Busy(msg)
        } else if lower.contains("not found") || lower.contains("no device") {
            CaptureError::NotFound
        } else {
            CaptureError::Other(msg)
        }
    }

    impl NokhwaSource {
        pub fn open(
            dev: CameraDevice,
            width: u32,
            height: u32,
            fps: u32,
        ) -> Result<Self, CaptureError> {
            let wanted = CameraFormat::new(Resolution::new(width, height), FrameFormat::MJPEG, fps);
            let req = RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(wanted));
            let mut cam = Camera::new(CameraIndex::Index(dev.index), req)
                .or_else(|_| {
                    Camera::new(
                        CameraIndex::Index(dev.index),
                        RequestedFormat::new::<RgbFormat>(
                            RequestedFormatType::AbsoluteHighestFrameRate,
                        ),
                    )
                })
                .map_err(classify)?;
            cam.open_stream().map_err(classify)?;
            tracing::info!("camera '{}' opened: {}", dev.name, cam.camera_format());
            Ok(Self {
                cam,
                name: dev.name,
            })
        }
    }

    impl CameraSource for NokhwaSource {
        fn name(&self) -> String {
            self.name.clone()
        }

        fn read(&mut self, out: &mut RgbFrame) -> Result<(), CaptureError> {
            let buf = self
                .cam
                .frame()
                .map_err(|e| CaptureError::Disconnected(e.to_string()))?;
            let res = buf.resolution();
            out.reshape(res.width(), res.height());
            if buf.source_frame_format() == FrameFormat::YUYV {
                // Some AVFoundation cameras (e.g. FaceTime HD on Intel Macs) hand
                // out YUYV buffers with trailing padding (an extra row), which
                // nokhwa's size check rejects. Decode only the visible pixels.
                let need = res.width() as usize * res.height() as usize * 2;
                let data = buf.buffer();
                if data.len() < need {
                    return Err(CaptureError::Other(format!(
                        "short YUYV frame: {} < {need} bytes",
                        data.len()
                    )));
                }
                nokhwa::utils::buf_yuyv422_to_rgb(&data[..need], &mut out.data, false)
                    .map_err(|e| CaptureError::Other(e.to_string()))?;
                return Ok(());
            }
            buf.decode_image_to_buffer::<RgbFormat>(&mut out.data)
                .map_err(|e| CaptureError::Other(e.to_string()))?;
            Ok(())
        }
    }

    impl Drop for NokhwaSource {
        fn drop(&mut self) {
            let _ = self.cam.stop_stream();
        }
    }
}

/// Frames from a video file, an image, or a folder of images (looped),
/// paced in real time. Used for `--input` and tests.
pub struct FileSource {
    name: String,
    frames: Vec<(u64, RgbFrame)>,
    duration_ms: u64,
    started: Option<Instant>,
    last_index: Option<usize>,
    /// If false, frames are returned as fast as requested (tests).
    realtime: bool,
    frame_interval: Duration,
}

/// How long each image in a folder is shown.
const FOLDER_IMAGE_MS: u64 = 2000;
const MAX_FILE_SOURCE_MS: u64 = 60_000;

impl FileSource {
    pub fn open(path: &Path, max_width: u32) -> anyhow::Result<FileSource> {
        let mut resizer = Resizer::new();
        let mut frames: Vec<(u64, RgbFrame)> = Vec::new();
        let mut push = |pts: u64,
                        rgba: &[u8],
                        w: u32,
                        h: u32,
                        frames: &mut Vec<(u64, RgbFrame)>|
         -> anyhow::Result<()> {
            let (tw, th) = imgops::fit_within(w, h, max_width);
            let (tw, th) = (tw & !1, th & !1);
            let mut scaled = vec![0u8; (tw * th * 4) as usize];
            imgops::resize(
                &mut resizer,
                rgba,
                w,
                h,
                &mut scaled,
                tw.max(2),
                th.max(2),
                4,
                None,
                false,
            )?;
            let img = image::RgbaImage::from_raw(tw.max(2), th.max(2), scaled)
                .ok_or_else(|| anyhow::anyhow!("size"))?;
            frames.push((pts, RgbFrame::from_rgba(&img)));
            Ok(())
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        let duration_ms;
        if path.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(path)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    matches!(
                        decode::extension(p).as_str(),
                        "png" | "jpg" | "jpeg" | "bmp" | "webp"
                    )
                })
                .collect();
            files.sort();
            if files.is_empty() {
                anyhow::bail!("no images in {}", path.display());
            }
            for (i, f) in files.iter().enumerate() {
                let img = image_anim::decode_still(f)?;
                push(
                    i as u64 * FOLDER_IMAGE_MS,
                    img.as_raw(),
                    img.width(),
                    img.height(),
                    &mut frames,
                )?;
            }
            duration_ms = files.len() as u64 * FOLDER_IMAGE_MS;
        } else {
            match decode::kind_from_ext(path) {
                Some(crate::memes::model::MemeKind::Video) => {
                    let dec = decode::system_decoder()
                        .ok_or_else(|| anyhow::anyhow!("no video decoder on this platform"))?;
                    let mut err = None;
                    let mut last = 0;
                    let meta =
                        dec.decode(path, 0, Some(MAX_FILE_SOURCE_MS), &mut |pts, rgba, w, h| {
                            if let Err(e) = push(pts, rgba, w, h, &mut frames) {
                                err = Some(e);
                                return false;
                            }
                            last = pts;
                            true
                        })?;
                    if let Some(e) = err {
                        return Err(e);
                    }
                    duration_ms = meta.duration_ms.min(MAX_FILE_SOURCE_MS).max(last + 33);
                }
                _ => {
                    let mut err = None;
                    let (dur, _) = image_anim::for_each_frame(path, &mut |pts, img| {
                        if let Err(e) =
                            push(pts, img.as_raw(), img.width(), img.height(), &mut frames)
                        {
                            err = Some(e);
                            return false;
                        }
                        true
                    })?;
                    if let Some(e) = err {
                        return Err(e);
                    }
                    duration_ms = dur.max(1);
                }
            }
        }
        if frames.is_empty() {
            anyhow::bail!("{} has no frames", path.display());
        }
        Ok(FileSource {
            name,
            frames,
            duration_ms,
            started: None,
            last_index: None,
            realtime: true,
            frame_interval: Duration::from_millis(33),
        })
    }

    /// Frames are delivered immediately, advancing one source frame per read.
    pub fn non_realtime(mut self) -> Self {
        self.realtime = false;
        self
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }
}

impl CameraSource for FileSource {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn read(&mut self, out: &mut RgbFrame) -> Result<(), CaptureError> {
        let idx = if self.realtime {
            std::thread::sleep(self.frame_interval);
            let start = *self.started.get_or_insert_with(Instant::now);
            let t = start.elapsed().as_millis() as u64 % self.duration_ms.max(1);
            self.frames
                .partition_point(|(p, _)| *p <= t)
                .saturating_sub(1)
        } else {
            self.last_index
                .map(|i| (i + 1) % self.frames.len())
                .unwrap_or(0)
        };
        self.last_index = Some(idx);
        let f = &self.frames[idx].1;
        out.reshape(f.width, f.height);
        out.data.copy_from_slice(&f.data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn folder_source_cycles_images() {
        let dir = tempfile::tempdir().unwrap();
        RgbaImage::from_pixel(64, 48, Rgba([255, 0, 0, 255]))
            .save(dir.path().join("a.png"))
            .unwrap();
        RgbaImage::from_pixel(64, 48, Rgba([0, 0, 255, 255]))
            .save(dir.path().join("b.png"))
            .unwrap();
        let mut src = FileSource::open(dir.path(), 1280).unwrap().non_realtime();
        assert_eq!(src.frame_count(), 2);
        let mut f = RgbFrame::default();
        src.read(&mut f).unwrap();
        assert_eq!((f.width, f.height), (64, 48));
        assert_eq!(f.pixel(10, 10), [255, 0, 0]);
        src.read(&mut f).unwrap();
        assert_eq!(f.pixel(10, 10), [0, 0, 255]);
        src.read(&mut f).unwrap();
        assert_eq!(f.pixel(10, 10), [255, 0, 0]);
    }

    #[test]
    fn large_image_is_downscaled() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("big.png");
        RgbaImage::from_pixel(2000, 1000, Rgba([1, 2, 3, 255]))
            .save(&p)
            .unwrap();
        let mut src = FileSource::open(&p, 1280).unwrap().non_realtime();
        let mut f = RgbFrame::default();
        src.read(&mut f).unwrap();
        assert_eq!((f.width, f.height), (1280, 640));
    }
}
