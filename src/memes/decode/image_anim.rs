//! Still images and animations (GIF, animated WebP, APNG) via the `image` crate.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use image::{AnimationDecoder, ImageDecoder, ImageFormat, ImageReader};

use super::DecodeError;

fn open_err(e: impl std::fmt::Display) -> DecodeError {
    DecodeError::Open(e.to_string())
}

fn dec_err(e: impl std::fmt::Display) -> DecodeError {
    DecodeError::Decode(e.to_string())
}

/// Sniff the real format from content (extensions lie).
pub fn sniff_format(path: &Path) -> Option<ImageFormat> {
    ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .format()
}

/// Decode a still image as RGBA8.
pub fn decode_still(path: &Path) -> Result<image::RgbaImage, DecodeError> {
    let reader = ImageReader::open(path)
        .map_err(open_err)?
        .with_guessed_format()
        .map_err(open_err)?;
    let mut reader = reader;
    reader.no_limits();
    Ok(reader.decode().map_err(dec_err)?.to_rgba8())
}

/// Iterate over the frames of an animation. `sink(pts_ms, frame)` returns false to stop.
/// Returns the total duration in ms (0 for single-frame files).
/// Non-animated files produce exactly one frame.
pub fn for_each_frame(
    path: &Path,
    sink: &mut dyn FnMut(u64, &image::RgbaImage) -> bool,
) -> Result<(u64, u32), DecodeError> {
    let fmt = sniff_format(path)
        .ok_or_else(|| DecodeError::Unsupported("unknown image format".into()))?;
    let open = || File::open(path).map(BufReader::new).map_err(open_err);
    let frames: Option<image::Frames> = match fmt {
        ImageFormat::Gif => Some(
            image::codecs::gif::GifDecoder::new(open()?)
                .map_err(dec_err)?
                .into_frames(),
        ),
        ImageFormat::WebP => {
            let d = image::codecs::webp::WebPDecoder::new(open()?).map_err(dec_err)?;
            if d.has_animation() {
                Some(d.into_frames())
            } else {
                None
            }
        }
        ImageFormat::Png => {
            let d = image::codecs::png::PngDecoder::new(open()?).map_err(dec_err)?;
            if d.is_apng().map_err(dec_err)? {
                Some(d.apng().map_err(dec_err)?.into_frames())
            } else {
                None
            }
        }
        _ => None,
    };
    match frames {
        None => {
            let img = decode_still(path)?;
            sink(0, &img);
            Ok((0, 1))
        }
        Some(frames) => {
            let mut t = 0u64;
            let mut n = 0u32;
            for f in frames {
                let f = f.map_err(dec_err)?;
                let (num, den) = f.delay().numer_denom_ms();
                let mut delay = num.checked_div(den).map(|d| d as u64).unwrap_or(100);
                // Browsers treat tiny delays as 100 ms; do the same.
                if delay <= 10 {
                    delay = 100;
                }
                n += 1;
                if !sink(t, f.buffer()) {
                    return Ok((t + delay, n));
                }
                t += delay;
            }
            if n == 0 {
                return Err(DecodeError::Decode("animation has no frames".into()));
            }
            Ok((if n > 1 { t } else { 0 }, n))
        }
    }
}

/// Dimensions without full decode.
pub fn dimensions(path: &Path) -> Result<(u32, u32), DecodeError> {
    let r = ImageReader::open(path)
        .map_err(open_err)?
        .with_guessed_format()
        .map_err(open_err)?;
    let d = r.into_decoder().map_err(dec_err)?;
    Ok(d.dimensions())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba, RgbaImage};

    #[test]
    fn decodes_gif_frames_with_timing() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.gif");
        {
            let f = File::create(&p).unwrap();
            let mut enc = GifEncoder::new(f);
            for i in 0..3u8 {
                let img = RgbaImage::from_pixel(4, 4, Rgba([i * 80, 0, 0, 255]));
                enc.encode_frame(Frame::from_parts(
                    img,
                    0,
                    0,
                    Delay::from_numer_denom_ms(200, 1),
                ))
                .unwrap();
            }
        }
        let mut pts = Vec::new();
        let (dur, n) = for_each_frame(&p, &mut |t, f| {
            assert_eq!(f.dimensions(), (4, 4));
            pts.push(t);
            true
        })
        .unwrap();
        assert_eq!(n, 3);
        assert_eq!(pts, vec![0, 200, 400]);
        assert_eq!(dur, 600);
    }

    #[test]
    fn still_png_is_one_frame() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.png");
        RgbaImage::from_pixel(3, 2, Rgba([1, 2, 3, 128]))
            .save(&p)
            .unwrap();
        let mut count = 0;
        let (dur, n) = for_each_frame(&p, &mut |_, f| {
            assert_eq!(f.get_pixel(0, 0).0, [1, 2, 3, 128]);
            count += 1;
            true
        })
        .unwrap();
        assert_eq!((dur, n, count), (0, 1, 1));
        assert_eq!(dimensions(&p).unwrap(), (3, 2));
    }

    #[test]
    fn garbage_is_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.png");
        std::fs::write(&p, b"not an image").unwrap();
        assert!(for_each_frame(&p, &mut |_, _| true).is_err());
    }
}
