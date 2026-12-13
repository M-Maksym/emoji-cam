//! SIMD image resizing helpers on raw buffers (wrapping `fast_image_resize`).

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

/// Resize a packed buffer. `crop` = (left, top, width, height) in source pixels.
/// `bpp` is 3 (RGB) or 4 (RGBA; alpha-aware resampling).
#[allow(clippy::too_many_arguments)]
pub fn resize(
    resizer: &mut Resizer,
    src: &[u8],
    sw: u32,
    sh: u32,
    dst: &mut [u8],
    dw: u32,
    dh: u32,
    bpp: usize,
    crop: Option<(f64, f64, f64, f64)>,
    fast: bool,
) -> anyhow::Result<()> {
    let pt = if bpp == 4 {
        PixelType::U8x4
    } else {
        PixelType::U8x3
    };
    let src_img = ImageRef::new(sw, sh, src, pt)?;
    let mut dst_img = Image::from_slice_u8(dw, dh, dst, pt)?;
    let alg = if fast {
        ResizeAlg::Interpolation(FilterType::Bilinear)
    } else {
        ResizeAlg::Convolution(FilterType::Bilinear)
    };
    let mut opts = ResizeOptions::new().resize_alg(alg).use_alpha(bpp == 4);
    if let Some((l, t, w, h)) = crop {
        opts = opts.crop(l, t, w, h);
    }
    resizer.resize(&src_img, &mut dst_img, &opts)?;
    Ok(())
}

/// Crop rectangle that makes `sw×sh` fill `dw×dh` with the same aspect (centre crop).
pub fn cover_crop(sw: u32, sh: u32, dw: u32, dh: u32) -> (f64, f64, f64, f64) {
    let (sw, sh, dw, dh) = (sw as f64, sh as f64, dw as f64, dh as f64);
    let src_aspect = sw / sh;
    let dst_aspect = dw / dh;
    if src_aspect > dst_aspect {
        let w = sh * dst_aspect;
        ((sw - w) / 2.0, 0.0, w, sh)
    } else {
        let h = sw / dst_aspect;
        (0.0, (sh - h) / 2.0, sw, h)
    }
}

/// Size that fits `w×h` into a box with longer side `max_side`, never upscaling.
pub fn fit_within(w: u32, h: u32, max_side: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= max_side || long == 0 {
        return (w.max(1), h.max(1));
    }
    let s = max_side as f64 / long as f64;
    (
        ((w as f64 * s).round() as u32).max(1),
        ((h as f64 * s).round() as u32).max(1),
    )
}

/// Resize an `image::RgbaImage` (convenience for import / thumbnails).
pub fn resize_rgba_image(
    resizer: &mut Resizer,
    img: &image::RgbaImage,
    w: u32,
    h: u32,
) -> anyhow::Result<image::RgbaImage> {
    if img.width() == w && img.height() == h {
        return Ok(img.clone());
    }
    let mut out = vec![0u8; (w * h * 4) as usize];
    resize(
        resizer,
        img.as_raw(),
        img.width(),
        img.height(),
        &mut out,
        w,
        h,
        4,
        None,
        false,
    )?;
    image::RgbaImage::from_raw(w, h, out).ok_or_else(|| anyhow::anyhow!("buffer size"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_crop_wide_source() {
        let (l, t, w, h) = cover_crop(1920, 1080, 640, 480);
        assert!((w / h - 4.0 / 3.0).abs() < 1e-6);
        assert_eq!(t, 0.0);
        assert!((l - (1920.0 - 1440.0) / 2.0).abs() < 1e-6);
    }

    #[test]
    fn cover_crop_tall_source() {
        let (l, t, w, h) = cover_crop(640, 480, 1280, 720);
        assert_eq!(l, 0.0);
        assert!((w / h - 16.0 / 9.0).abs() < 1e-6);
        assert!(t > 0.0);
    }

    #[test]
    fn fit_within_no_upscale() {
        assert_eq!(fit_within(100, 50, 480), (100, 50));
        assert_eq!(fit_within(960, 480, 480), (480, 240));
        assert_eq!(fit_within(300, 1200, 480), (120, 480));
    }

    #[test]
    fn resize_rgb_runs() {
        let mut r = Resizer::new();
        let src = vec![200u8; 8 * 8 * 3];
        let mut dst = vec![0u8; 4 * 4 * 3];
        resize(&mut r, &src, 8, 8, &mut dst, 4, 4, 3, None, true).unwrap();
        assert!(dst.iter().all(|&v| v == 200));
    }
}
