//! Windows video decoding via Media Foundation `IMFSourceReader` (RGB32 output).
//!
//! Media Foundation DLLs are delay-loaded (see build.rs) so that the app
//! still starts on Windows N/KN editions without the Media Feature Pack;
//! we check for the DLLs before touching any MF API.

use std::path::Path;

use windows::core::{GUID, HSTRING};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::Media::MediaFoundation::*;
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

struct Format {
    width: u32,
    height: u32,
    stride: i32,
}

fn mf_err(ctx: &str) -> impl Fn(windows::core::Error) -> DecodeError + '_ {
    move |e| DecodeError::Unsupported(format!("{ctx}: {}", e.message()))
}

unsafe fn current_format(reader: &IMFSourceReader) -> Result<Format, DecodeError> {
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
    Ok(Format {
        width,
        height,
        stride,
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
    let fmt = current_format(&reader)?;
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
            width: fmt.width,
            height: fmt.height,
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
            let mut fmt = current_format(&reader)?;
            let mut rgba = Vec::new();
            let mut flipped = Vec::new();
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
                    fmt = current_format(&reader)?;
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
                let abs_stride = (fmt.stride.unsigned_abs() as usize).max(w * 4);
                let ok = !ptr.is_null() && h > 0 && (len as usize) >= abs_stride * (h - 1) + w * 4;
                if ok {
                    let data = std::slice::from_raw_parts(ptr, len as usize);
                    if fmt.stride < 0 {
                        // Bottom-up: flip rows into a top-down buffer.
                        flipped.resize(abs_stride * h, 0);
                        for y in 0..h {
                            let src =
                                &data[(h - 1 - y) * abs_stride..(h - 1 - y) * abs_stride + w * 4];
                            flipped[y * abs_stride..y * abs_stride + w * 4].copy_from_slice(src);
                        }
                        bgra_to_rgba(&flipped, w, h, abs_stride, &mut rgba);
                    } else {
                        bgra_to_rgba(data, w, h, abs_stride, &mut rgba);
                    }
                }
                let _ = buffer.Unlock();
                if !ok {
                    return Err(DecodeError::Decode("unexpected buffer size".into()));
                }
                if !sink(pts_ms, &rgba, fmt.width, fmt.height) {
                    break;
                }
            }
            Ok(meta)
        }
    }
}
