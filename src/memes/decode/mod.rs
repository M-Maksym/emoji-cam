//! Media decoding: still images and animations via the `image` crate, video
//! via the operating system (Media Foundation / AVFoundation). No FFmpeg.

pub mod image_anim;

#[cfg(target_os = "macos")]
pub mod avf;
#[cfg(windows)]
pub mod mf;

use std::path::Path;

use thiserror::Error;

use super::model::MemeKind;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("Формат не підтримується, конвертуйте в MP4 ({0})")]
    Unsupported(String),
    #[error("Не вдалося відкрити файл: {0}")]
    Open(String),
    #[error("Помилка декодування: {0}")]
    Decode(String),
    #[error("{0}")]
    MissingCodecs(String),
    #[error("Скасовано")]
    Cancelled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VideoMeta {
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
    pub fps: f32,
}

/// Callback receiving (pts_ms relative to source start, RGBA frame, w, h).
/// Return `false` to stop decoding.
pub type FrameSink<'a> = dyn FnMut(u64, &[u8], u32, u32) -> bool + 'a;

/// System video decoder.
pub trait VideoDecoder {
    fn probe(&self, path: &Path) -> Result<VideoMeta, DecodeError>;
    /// Decode frames in `[start_ms, end_ms)` (end None = until the end).
    fn decode(
        &self,
        path: &Path,
        start_ms: u64,
        end_ms: Option<u64>,
        sink: &mut FrameSink,
    ) -> Result<VideoMeta, DecodeError>;
}

pub fn system_decoder() -> Option<Box<dyn VideoDecoder>> {
    #[cfg(target_os = "macos")]
    {
        Some(Box::new(avf::AvfDecoder))
    }
    #[cfg(windows)]
    {
        Some(Box::new(mf::MfDecoder))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "bmp", "webp", "gif", "apng"];
pub const VIDEO_EXTS: &[&str] = &["mp4", "mov", "m4v", "webm", "avi", "mkv"];

pub fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn is_supported(path: &Path) -> bool {
    let e = extension(path);
    IMAGE_EXTS.contains(&e.as_str()) || VIDEO_EXTS.contains(&e.as_str())
}

/// Coarse kind from the extension; animations are confirmed by frame count during import.
pub fn kind_from_ext(path: &Path) -> Option<MemeKind> {
    let e = extension(path);
    match e.as_str() {
        "png" | "jpg" | "jpeg" | "bmp" => Some(MemeKind::Image),
        "gif" | "webp" | "apng" => Some(MemeKind::Animation),
        _ if VIDEO_EXTS.contains(&e.as_str()) => Some(MemeKind::Video),
        _ => None,
    }
}

/// Convert BGRA rows with stride into packed RGBA.
pub fn bgra_to_rgba(src: &[u8], width: usize, height: usize, stride: usize, out: &mut Vec<u8>) {
    out.resize(width * height * 4, 0);
    for y in 0..height {
        let row = &src[y * stride..y * stride + width * 4];
        let dst = &mut out[y * width * 4..(y + 1) * width * 4];
        for (s, d) in row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0.iter_mut())
        {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(kind_from_ext(Path::new("a.PNG")), Some(MemeKind::Image));
        assert_eq!(kind_from_ext(Path::new("a.gif")), Some(MemeKind::Animation));
        assert_eq!(kind_from_ext(Path::new("a.Mp4")), Some(MemeKind::Video));
        assert_eq!(kind_from_ext(Path::new("a.txt")), None);
        assert!(is_supported(Path::new("x.mov")));
        assert!(!is_supported(Path::new("x.exe")));
    }

    #[test]
    fn bgra_conversion_with_stride() {
        let src = [
            1, 2, 3, 0, 4, 5, 6, 0, 9, 9, 9, 9, 7, 8, 9, 0, 10, 11, 12, 0, 9, 9, 9, 9,
        ];
        let mut out = Vec::new();
        bgra_to_rgba(&src, 2, 2, 12, &mut out);
        assert_eq!(
            out,
            vec![3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]
        );
    }
}
