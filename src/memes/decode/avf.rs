//! macOS video decoding with AVFoundation `AVAssetReader` (BGRA output).

use std::path::Path;

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVMediaTypeVideo,
    AVURLAsset,
};
use objc2_core_foundation::CFString;
use objc2_core_media::{CMTime, CMTimeRange};
use objc2_core_video::{
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA, CVPixelBufferGetBaseAddress,
    CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use super::{bgra_to_rgba, DecodeError, FrameSink, VideoDecoder, VideoMeta};

pub struct AvfDecoder;

struct Opened {
    asset: Retained<AVURLAsset>,
    track: Retained<AVAssetTrack>,
    meta: VideoMeta,
}

fn open(path: &Path) -> Result<Opened, DecodeError> {
    let path_str = path
        .to_str()
        .ok_or_else(|| DecodeError::Open("non-UTF8 path".into()))?;
    unsafe {
        let ns_path = NSString::from_str(path_str);
        let url = NSURL::fileURLWithPath(&ns_path);
        let asset = AVURLAsset::URLAssetWithURL_options(&url, None);
        let media_type =
            AVMediaTypeVideo.ok_or_else(|| DecodeError::Open("AVMediaTypeVideo missing".into()))?;
        #[allow(deprecated)]
        let tracks = asset.tracksWithMediaType(media_type);
        let track = tracks.firstObject().ok_or_else(|| {
            DecodeError::Unsupported(
                "файл не містить відеодоріжки або кодек не підтримується".into(),
            )
        })?;
        let size = track.naturalSize();
        let duration = asset.duration().seconds();
        let fps = track.nominalFrameRate();
        let meta = VideoMeta {
            width: size.width.abs().round() as u32,
            height: size.height.abs().round() as u32,
            duration_ms: if duration.is_finite() && duration > 0.0 {
                (duration * 1000.0) as u64
            } else {
                0
            },
            fps: if fps > 0.0 { fps } else { 30.0 },
        };
        Ok(Opened { asset, track, meta })
    }
}

impl VideoDecoder for AvfDecoder {
    fn probe(&self, path: &Path) -> Result<VideoMeta, DecodeError> {
        autoreleasepool(|_| open(path).map(|o| o.meta))
    }

    fn decode(
        &self,
        path: &Path,
        start_ms: u64,
        end_ms: Option<u64>,
        sink: &mut FrameSink,
    ) -> Result<VideoMeta, DecodeError> {
        let o = autoreleasepool(|_| open(path))?;
        unsafe {
            let reader = AVAssetReader::assetReaderWithAsset_error(&o.asset)
                .map_err(|e| DecodeError::Open(e.localizedDescription().to_string()))?;
            let key: &CFString = kCVPixelBufferPixelFormatTypeKey;
            let key: &NSString = &*(key as *const CFString as *const NSString);
            let value = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
            let settings: Retained<NSDictionary<NSString, AnyObject>> =
                NSDictionary::from_slices(&[key], &[&*value as &AnyObject]);
            let output = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(
                &o.track,
                Some(&settings),
            );
            output.setAlwaysCopiesSampleData(false);
            reader.addOutput(&output);
            if start_ms > 0 || end_ms.is_some() {
                let start = CMTime::with_seconds(start_ms as f64 / 1000.0, 600);
                let dur_ms = end_ms
                    .map(|e| e.saturating_sub(start_ms))
                    .unwrap_or(u64::MAX / 4);
                let dur_ms = dur_ms.min(o.meta.duration_ms.saturating_sub(start_ms).max(1) + 1000);
                let duration = CMTime::with_seconds(dur_ms as f64 / 1000.0, 600);
                reader.setTimeRange(CMTimeRange { start, duration });
            }
            if !reader.startReading() {
                let msg = reader
                    .error()
                    .map(|e| e.localizedDescription().to_string())
                    .unwrap_or_default();
                return Err(DecodeError::Unsupported(msg));
            }
            let mut rgba = Vec::new();
            loop {
                let more = autoreleasepool(|_| -> Result<bool, DecodeError> {
                    let Some(sample) = output.copyNextSampleBuffer() else {
                        return Ok(false);
                    };
                    let pts = sample.presentation_time_stamp().seconds();
                    let pts_ms = if pts.is_finite() {
                        (pts * 1000.0).max(0.0) as u64
                    } else {
                        0
                    };
                    if let Some(end) = end_ms {
                        if pts_ms >= end {
                            return Ok(false);
                        }
                    }
                    let Some(img) = sample.image_buffer() else {
                        return Ok(true);
                    };
                    if CVPixelBufferLockBaseAddress(&img, CVPixelBufferLockFlags::ReadOnly) != 0 {
                        return Err(DecodeError::Decode(
                            "CVPixelBufferLockBaseAddress failed".into(),
                        ));
                    }
                    let w = CVPixelBufferGetWidth(&img);
                    let h = CVPixelBufferGetHeight(&img);
                    let stride = CVPixelBufferGetBytesPerRow(&img);
                    let base = CVPixelBufferGetBaseAddress(&img) as *const u8;
                    if base.is_null() || stride < w * 4 {
                        CVPixelBufferUnlockBaseAddress(&img, CVPixelBufferLockFlags::ReadOnly);
                        return Err(DecodeError::Decode("unexpected pixel buffer layout".into()));
                    }
                    let src = std::slice::from_raw_parts(base, stride * h);
                    bgra_to_rgba(src, w, h, stride, &mut rgba);
                    CVPixelBufferUnlockBaseAddress(&img, CVPixelBufferLockFlags::ReadOnly);
                    Ok(sink(pts_ms, &rgba, w as u32, h as u32))
                })?;
                if !more {
                    break;
                }
            }
            if reader.status() == AVAssetReaderStatus::Failed {
                let msg = reader
                    .error()
                    .map(|e| e.localizedDescription().to_string())
                    .unwrap_or_default();
                return Err(DecodeError::Decode(msg));
            }
            reader.cancelReading();
        }
        Ok(o.meta)
    }
}
