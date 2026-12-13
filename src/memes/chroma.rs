//! Chroma keying (green/blue screen removal), applied while building clips.

use super::model::ChromaKey;

/// Convert RGB to (Cb, Cr) chroma in 0..1, which is robust to lighting changes
/// on the screen colour.
fn chroma(r: f32, g: f32, b: f32) -> (f32, f32) {
    let y = 0.299 * r + 0.587 * g + 0.114 * b;
    let cb = (b - y) * 0.564 + 0.5;
    let cr = (r - y) * 0.713 + 0.5;
    (cb, cr)
}

/// Make pixels close to `key.color` transparent, with a soft edge, and
/// reduce colour spill on the remaining edge pixels. Operates on RGBA in place.
pub fn apply(rgba: &mut [u8], key: &ChromaKey) {
    let [kr, kg, kb] = key.color.map(|c| c as f32 / 255.0);
    let (kcb, kcr) = chroma(kr, kg, kb);
    let tol = key.tolerance.clamp(0.0, 1.0) * 0.5;
    let soft = key.softness.clamp(0.0, 1.0) * 0.5 + 1e-4;
    let key_is_green = kg >= kr && kg >= kb;
    for px in rgba.as_chunks_mut::<4>().0 {
        let (r, g, b) = (
            px[0] as f32 / 255.0,
            px[1] as f32 / 255.0,
            px[2] as f32 / 255.0,
        );
        let (cb, cr) = chroma(r, g, b);
        let d = ((cb - kcb).powi(2) + (cr - kcr).powi(2)).sqrt();
        let alpha = if d <= tol {
            0.0
        } else if d >= tol + soft {
            1.0
        } else {
            (d - tol) / soft
        };
        if alpha < 1.0 {
            // Despill: clamp the key channel on semi-transparent edge pixels.
            if key_is_green {
                let lim = (r + b) * 0.5;
                if g > lim {
                    px[1] = (lim * 255.0) as u8;
                }
            } else if kb >= kr {
                let lim = (r + g) * 0.5;
                if b > lim {
                    px[2] = (lim * 255.0) as u8;
                }
            }
        }
        px[3] = ((px[3] as f32) * alpha).round() as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn green_becomes_transparent_other_colours_stay() {
        let key = ChromaKey {
            color: [0, 255, 0],
            tolerance: 0.45,
            softness: 0.1,
        };
        let mut px = vec![
            0, 255, 0, 255, // pure green
            30, 200, 40, 255, // slightly different green
            200, 40, 40, 255, // red
            240, 200, 170, 255, // skin
            255, 255, 255, 255, // white
        ];
        apply(&mut px, &key);
        assert_eq!(px[3], 0);
        assert_eq!(px[7], 0);
        assert_eq!(px[11], 255);
        assert_eq!(px[15], 255);
        assert_eq!(px[19], 255);
    }

    #[test]
    fn soft_edge_is_partial() {
        let key = ChromaKey {
            color: [0, 255, 0],
            tolerance: 0.1,
            softness: 0.8,
        };
        let mut px = vec![100, 200, 100, 255];
        apply(&mut px, &key);
        assert!(px[3] > 0 && px[3] < 255, "alpha {}", px[3]);
    }

    #[test]
    fn blue_screen() {
        let key = ChromaKey {
            color: [0, 0, 255],
            tolerance: 0.3,
            softness: 0.1,
        };
        let mut px = vec![10, 20, 240, 255, 0, 255, 0, 255];
        apply(&mut px, &key);
        assert_eq!(px[3], 0);
        assert_eq!(px[7], 255);
    }

    #[test]
    fn keeps_existing_alpha() {
        let key = ChromaKey {
            color: [0, 255, 0],
            tolerance: 0.2,
            softness: 0.1,
        };
        let mut px = vec![255, 0, 0, 128];
        apply(&mut px, &key);
        assert_eq!(px[3], 128);
    }
}
