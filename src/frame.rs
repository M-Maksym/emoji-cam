//! Frame buffers shared between pipeline threads.

use crossbeam_channel::{Receiver, Sender};

/// Packed RGB24 frame, top-down rows, no padding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RgbFrame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl RgbFrame {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0; (width * height * 3) as usize],
        }
    }

    pub fn filled(width: u32, height: u32, rgb: [u8; 3]) -> Self {
        let mut f = Self::new(width, height);
        f.fill(rgb);
        f
    }

    pub fn fill(&mut self, rgb: [u8; 3]) {
        for px in self.data.as_chunks_mut::<3>().0 {
            px.copy_from_slice(&rgb);
        }
    }

    /// Resize in place keeping the allocation when possible.
    pub fn reshape(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.data.resize((width * height * 3) as usize, 0);
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.width + x) * 3) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    pub fn from_rgba(img: &image::RgbaImage) -> Self {
        let mut data = Vec::with_capacity((img.width() * img.height() * 3) as usize);
        for p in img.pixels() {
            data.extend_from_slice(&p.0[..3]);
        }
        Self {
            width: img.width(),
            height: img.height(),
            data,
        }
    }

    pub fn to_rgb_image(&self) -> image::RgbImage {
        image::RgbImage::from_raw(self.width, self.height, self.data.clone())
            .unwrap_or_else(|| image::RgbImage::new(self.width, self.height))
    }

    /// Mirror horizontally in place.
    pub fn mirror(&mut self) {
        let w = self.width as usize;
        for row in self.data.chunks_exact_mut(w * 3) {
            for x in 0..w / 2 {
                let (a, b) = (x * 3, (w - 1 - x) * 3);
                for c in 0..3 {
                    row.swap(a + c, b + c);
                }
            }
        }
    }
}

/// A camera frame that returns its buffer to a pool when dropped, so the
/// capture thread does not allocate a fresh multi-megabyte buffer every frame.
pub struct PooledFrame {
    pub frame: RgbFrame,
    pub seq: u64,
    pub captured_at: std::time::Instant,
    pool: Option<Sender<Vec<u8>>>,
}

impl PooledFrame {
    pub fn unpooled(frame: RgbFrame, seq: u64) -> Self {
        Self {
            frame,
            seq,
            captured_at: std::time::Instant::now(),
            pool: None,
        }
    }
}

impl Drop for PooledFrame {
    fn drop(&mut self) {
        if let Some(pool) = &self.pool {
            let _ = pool.try_send(std::mem::take(&mut self.frame.data));
        }
    }
}

/// Small bounded pool of byte buffers.
pub struct FramePool {
    tx: Sender<Vec<u8>>,
    rx: Receiver<Vec<u8>>,
}

impl Default for FramePool {
    fn default() -> Self {
        Self::new(6)
    }
}

impl FramePool {
    pub fn new(capacity: usize) -> Self {
        let (tx, rx) = crossbeam_channel::bounded(capacity);
        Self { tx, rx }
    }

    /// Get a buffer (possibly recycled) of `len` bytes. Contents are unspecified.
    pub fn take(&self, len: usize) -> Vec<u8> {
        let mut v = self.rx.try_recv().unwrap_or_default();
        v.resize(len, 0);
        v
    }

    pub fn wrap(&self, frame: RgbFrame, seq: u64) -> PooledFrame {
        PooledFrame {
            frame,
            seq,
            captured_at: std::time::Instant::now(),
            pool: Some(self.tx.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_swaps_pixels() {
        let mut f = RgbFrame::new(3, 1);
        f.data = vec![1, 1, 1, 2, 2, 2, 3, 3, 3];
        f.mirror();
        assert_eq!(f.data, vec![3, 3, 3, 2, 2, 2, 1, 1, 1]);
    }

    #[test]
    fn pool_recycles_buffers() {
        let pool = FramePool::new(2);
        let buf = pool.take(12);
        let ptr = buf.as_ptr();
        let f = pool.wrap(
            RgbFrame {
                width: 2,
                height: 2,
                data: buf,
            },
            1,
        );
        drop(f);
        let again = pool.take(12);
        assert_eq!(again.as_ptr(), ptr);
    }
}
