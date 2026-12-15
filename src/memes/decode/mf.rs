//! Windows video decoding via Media Foundation `IMFSourceReader` (RGB32 output).
//!
//! Media Foundation DLLs are delay-loaded (see build.rs) so that the app
//! still starts on Windows N/KN editions without the Media Feature Pack;
//! we check for the DLLs before touching any MF API.

use std::path::Path;

use windows::core::{GUID, HSTRING};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::LoadLibraryW;

use super::{bgra_to_rgba, DecodeError, FrameSink, VideoDecoder, VideoMeta};

pub const MEDIA_FEATURE_PACK_URL: &str =
    "https://support.microsoft.com/topic/media-feature-pack-list-for-windows-n-editions-c1c6fffa-d052-8338-7a79-a4bb980a700a";

pub struct MfDecoder;

/// True when Media Foundation is installed (false on Windows N without the Media Feature Pack).
pub fn media_foundation_available() -> bool {
    unsafe {
        LoadLibraryW(&HSTRING::from("mfplat.dll")).is_ok()
            && LoadLibraryW(&HSTRING::from("mfreadwrite.dll")).is_ok()
    }
}

fn missing_codecs() -> DecodeError {
    DecodeError::MissingCodecs(format!(
        "У цій версії Windows немає Media Foundation (редакція N/KN). Встановіть Media Feature Pack: {MEDIA_FEATURE_PACK_URL}. Фото й GIF працюють і без нього."
    ))
}

struct MfSession {
    com: bool,
}

impl MfSession {
    fn start() -> Result<Self, DecodeError> {
        if !media_foundation_available() {
            return Err(missing_codecs());
        }
        unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET)
                .map_err(|e| DecodeError::Open(format!("MFStartup: {e}")))?;
            Ok(Self { com })
        }
    }
}

impl Drop for MfSession {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            if self.com {
                CoUninitialize();
            }
        }
    }
}

const VIDEO_STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Decoder output layout. `width`/`height` are the buffer (coded) size, which
/// for H.264 is padded to a multiple of 16 (e.g. 640×368 for a 640×360 video);
/// `crop` is the visible area inside it.
struct Format {
    width: u32,
    height: u32,
    stride: i32,
    crop: Crop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Crop {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// Visible area from `MF_MT_MINIMUM_DISPLAY_APERTURE` (an `MFVideoArea` blob:
/// OffsetX {fract u16, value i16}, OffsetY {…}, Area {cx i32, cy i32}).
fn parse_aperture(blob: &[u8; 16], width: u32, height: u32) -> Option<Crop> {
    let i16_at = |o: usize| i16::from_le_bytes([blob[o], blob[o + 1]]);
    let i32_at = |o: usize| i32::from_le_bytes([blob[o], blob[o + 1], blob[o + 2], blob[o + 3]]);
    let (x, y) = (i16_at(2), i16_at(6));
    let (cx, cy) = (i32_at(8), i32_at(12));
    if x < 0 || y < 0 || cx <= 0 || cy <= 0 {
        return None;
    }
    let crop = Crop {
        x: x as u32,
        y: y as u32,
        width: cx as u32,
        height: cy as u32,
    };
    (crop.x + crop.width <= width && crop.y + crop.height <= height).then_some(crop)
}

fn mf_err(ctx: &str) -> impl Fn(windows::core::Error) -> DecodeError + '_ {
    move |e| DecodeError::Unsupported(format!("{ctx}: {}", e.message()))
}

/// `fallback` is the size reported when the stream was opened; used as the
/// visible area when the decoder pads the buffer but sets no display aperture.
unsafe fn current_format(
    reader: &IMFSourceReader,
    fallback: Option<(u32, u32)>,
) -> Result<Format, DecodeError> {
    let mt = reader
        .GetCurrentMediaType(VIDEO_STREAM)
        .map_err(mf_err("GetCurrentMediaType"))?;
    let size = mt
        .GetUINT64(&MF_MT_FRAME_SIZE)
        .map_err(mf_err("MF_MT_FRAME_SIZE"))?;
    let width = (size >> 32) as u32;
    let height = (size & 0xFFFF_FFFF) as u32;
    let stride = mt
        .GetUINT32(&MF_MT_DEFAULT_STRIDE)
        .map(|s| s as i32)
        .unwrap_or((width * 4) as i32);
    let mut blob = [0u8; 16];
    let aperture = mt
        .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut blob, None)
        .ok()
        .and_then(|_| parse_aperture(&blob, width, height));
    let crop = aperture.unwrap_or_else(|| match fallback {
        Some((w, h)) if w > 0 && h > 0 && w <= width && h <= height => Crop {
            x: 0,
            y: 0,
            width: w,
            height: h,
        },
        _ => Crop {
            x: 0,
            y: 0,
            width,
            height,
        },
    });
    Ok(Format {
        width,
        height,
        stride,
        crop,
    })
}

unsafe fn open_reader(path: &Path) -> Result<(IMFSourceReader, VideoMeta), DecodeError> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 2).map_err(mf_err("MFCreateAttributes"))?;
    let attrs =
        attrs.ok_or_else(|| DecodeError::Open("MFCreateAttributes returned null".into()))?;
    // Lets the reader convert decoder output (NV12 etc.) to RGB32 for us.
    attrs
        .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
        .map_err(mf_err("attrs"))?;
    let url = HSTRING::from(path.as_os_str());
    let reader =
        MFCreateSourceReaderFromURL(&url, &attrs).map_err(mf_err("MFCreateSourceReaderFromURL"))?;
    reader
        .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
        .map_err(mf_err("SetStreamSelection"))?;
    reader
        .SetStreamSelection(VIDEO_STREAM, true)
        .map_err(mf_err("no video stream"))?;
    let mt = MFCreateMediaType().map_err(mf_err("MFCreateMediaType"))?;
    mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
        .map_err(mf_err("media type"))?;
    mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
        .map_err(mf_err("media type"))?;
    reader
        .SetCurrentMediaType(VIDEO_STREAM, None, &mt)
        .map_err(mf_err("codec does not support RGB32 output"))?;
    let fmt = current_format(&reader, None)?;
    let fps = reader
        .GetCurrentMediaType(VIDEO_STREAM)
        .and_then(|t| t.GetUINT64(&MF_MT_FRAME_RATE))
        .map(|r| {
            let (num, den) = ((r >> 32) as f32, (r & 0xFFFF_FFFF) as f32);
            if den > 0.0 {
                num / den
            } else {
                30.0
            }
        })
        .unwrap_or(30.0);
    let duration_ms = reader
        .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
        .ok()
        .and_then(|pv| u64::try_from(&pv).ok())
        .map(|hns| hns / 10_000)
        .unwrap_or(0);
    Ok((
        reader,
        VideoMeta {
            width: fmt.crop.width,
            height: fmt.crop.height,
            duration_ms,
            fps,
        },
    ))
}

impl VideoDecoder for MfDecoder {
    fn probe(&self, path: &Path) -> Result<VideoMeta, DecodeError> {
        let _session = MfSession::start()?;
        unsafe { open_reader(path).map(|(_, m)| m) }
    }

    fn decode(
        &self,
        path: &Path,
        start_ms: u64,
        end_ms: Option<u64>,
        sink: &mut FrameSink,
    ) -> Result<VideoMeta, DecodeError> {
        let _session = MfSession::start()?;
        unsafe {
            let (reader, meta) = open_reader(path)?;
            if start_ms > 0 {
                let pos = PROPVARIANT::from((start_ms * 10_000) as i64);
                reader
                    .SetCurrentPosition(&GUID::zeroed(), &pos)
                    .map_err(mf_err("seek"))?;
            }
            let visible = Some((meta.width, meta.height));
            let mut fmt = current_format(&reader, visible)?;
            let mut rgba = Vec::new();
            let mut packed = Vec::new();
            loop {
                let mut flags = 0u32;
                let mut ts = 0i64;
                let mut sample: Option<IMFSample> = None;
                reader
                    .ReadSample(
                        VIDEO_STREAM,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut ts),
                        Some(&mut sample),
                    )
                    .map_err(|e| DecodeError::Decode(e.message().to_string()))?;
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    fmt = current_format(&reader, visible)?;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
                let Some(sample) = sample else { continue };
                let pts_ms = (ts.max(0) / 10_000) as u64;
                if pts_ms < start_ms {
                    continue; // seek lands on the previous keyframe
                }
                if let Some(end) = end_ms {
                    if pts_ms >= end {
                        break;
                    }
                }
                let buffer = sample
                    .ConvertToContiguousBuffer()
                    .map_err(|e| DecodeError::Decode(e.message().to_string()))?;
                let mut ptr: *mut u8 = std::ptr::null_mut();
                let mut len = 0u32;
                buffer
                    .Lock(&mut ptr, None, Some(&mut len))
                    .map_err(|e| DecodeError::Decode(e.message().to_string()))?;
                let (w, h) = (fmt.width as usize, fmt.height as usize);
                let c = fmt.crop;
                let abs_stride = (fmt.stride.unsigned_abs() as usize).max(w * 4);
                let ok = !ptr.is_null() && h > 0 && (len as usize) >= abs_stride * (h - 1) + w * 4;
                if ok {
                    let data = std::slice::from_raw_parts(ptr, len as usize);
                    // Copy the visible rows top-down into a packed BGRA buffer
                    // (bottom-up buffers have a negative stride).
                    let row_bytes = c.width as usize * 4;
                    packed.resize(row_bytes * c.height as usize, 0);
                    for y in 0..c.height as usize {
                        let sy = c.y as usize + y;
                        let src_row = if fmt.stride < 0 { h - 1 - sy } else { sy };
                        let off = src_row * abs_stride + c.x as usize * 4;
                        packed[y * row_bytes..(y + 1) * row_bytes]
                            .copy_from_slice(&data[off..off + row_bytes]);
                    }
                    bgra_to_rgba(
                        &packed,
                        c.width as usize,
                        c.height as usize,
                        row_bytes,
                        &mut rgba,
                    );
                }
                let _ = buffer.Unlock();
                if !ok {
                    return Err(DecodeError::Decode("unexpected buffer size".into()));
                }
                if !sink(pts_ms, &rgba, fmt.crop.width, fmt.crop.height) {
                    break;
                }
            }
            Ok(meta)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(x: i16, y: i16, cx: i32, cy: i32) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[2..4].copy_from_slice(&x.to_le_bytes());
        b[6..8].copy_from_slice(&y.to_le_bytes());
        b[8..12].copy_from_slice(&cx.to_le_bytes());
        b[12..16].copy_from_slice(&cy.to_le_bytes());
        b
    }

    #[test]
    fn aperture_crops_padded_h264_frame() {
        let c = parse_aperture(&blob(0, 0, 640, 360), 640, 368).unwrap();
        assert_eq!((c.x, c.y, c.width, c.height), (0, 0, 640, 360));
    }

    #[test]
    fn aperture_out_of_bounds_is_ignored() {
        assert!(parse_aperture(&blob(0, 10, 640, 360), 640, 368).is_none());
        assert!(parse_aperture(&blob(0, 0, 0, 360), 640, 368).is_none());
        assert!(parse_aperture(&blob(-1, 0, 640, 360), 640, 368).is_none());
    }
}
