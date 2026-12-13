//! `.clip` cache format: pre-decoded, pre-scaled RGBA frames, each compressed
//! with lz4, with a timing index at the start of the file.
//!
//! ```text
//! header  : magic "MEMECLIP" | version u32 | width u32 | height u32 | frame_count u32
//!           | has_alpha u8 | 3 reserved | params_hash u64 | duration_ms u64
//! index   : frame_count × (offset u64, compressed_len u32, pts_ms u32)
//! payload : lz4 blocks (raw, size = width*height*4)
//! ```
//! All integers little-endian. `offset` is absolute from file start.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use thiserror::Error;

pub const MAGIC: &[u8; 8] = b"MEMECLIP";
/// Bump when the encoding or the processing pipeline changes so caches rebuild.
pub const CLIP_VERSION: u32 = 1;
const HEADER_LEN: u64 = 8 + 4 * 4 + 4 + 8 + 8;
const INDEX_ENTRY_LEN: u64 = 8 + 4 + 4;

#[derive(Debug, Error)]
pub enum ClipError {
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("not a clip file")]
    BadMagic,
    #[error("clip format version {0} is not supported")]
    Version(u32),
    #[error("corrupt clip: {0}")]
    Corrupt(String),
    #[error("frame size mismatch")]
    FrameSize,
    #[error("clip has no frames")]
    Empty,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipHeader {
    pub width: u32,
    pub height: u32,
    pub frame_count: u32,
    pub has_alpha: bool,
    pub params_hash: u64,
    pub duration_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IndexEntry {
    pub offset: u64,
    pub len: u32,
    pub pts_ms: u32,
}

/// Streams frames to a temporary payload file, then writes header+index+payload.
pub struct ClipWriter {
    final_path: PathBuf,
    payload_path: PathBuf,
    payload: BufWriter<File>,
    width: u32,
    height: u32,
    has_alpha: bool,
    params_hash: u64,
    entries: Vec<(u64, u32, u32)>,
    payload_len: u64,
    last_pts: u32,
}

impl ClipWriter {
    pub fn create(
        path: &Path,
        width: u32,
        height: u32,
        params_hash: u64,
    ) -> Result<Self, ClipError> {
        let payload_path = path.with_extension("clip.payload.tmp");
        let payload = BufWriter::new(File::create(&payload_path)?);
        Ok(Self {
            final_path: path.to_path_buf(),
            payload_path,
            payload,
            width,
            height,
            has_alpha: false,
            params_hash,
            entries: Vec::new(),
            payload_len: 0,
            last_pts: 0,
        })
    }

    pub fn frame_count(&self) -> usize {
        self.entries.len()
    }

    /// Add an RGBA frame shown from `pts_ms` (relative to clip start).
    pub fn push(&mut self, rgba: &[u8], pts_ms: u32) -> Result<(), ClipError> {
        if rgba.len() != (self.width * self.height * 4) as usize {
            return Err(ClipError::FrameSize);
        }
        if !self.has_alpha && rgba.as_chunks::<4>().0.iter().any(|p| p[3] < 250) {
            self.has_alpha = true;
        }
        let pts = pts_ms.max(self.last_pts);
        self.last_pts = pts;
        let block = lz4_flex::block::compress(rgba);
        self.payload.write_all(&block)?;
        self.entries
            .push((self.payload_len, block.len() as u32, pts));
        self.payload_len += block.len() as u64;
        Ok(())
    }

    /// `duration_ms`: total duration (end of the last frame).
    pub fn finish(mut self, duration_ms: u64) -> Result<ClipHeader, ClipError> {
        self.payload.flush()?;
        drop(self.payload);
        let result = (|| {
            if self.entries.is_empty() {
                return Err(ClipError::Empty);
            }
            let header = ClipHeader {
                width: self.width,
                height: self.height,
                frame_count: self.entries.len() as u32,
                has_alpha: self.has_alpha,
                params_hash: self.params_hash,
                duration_ms: duration_ms.max(self.last_pts as u64 + 1),
            };
            let tmp = self.final_path.with_extension("clip.tmp");
            {
                let mut out = BufWriter::new(File::create(&tmp)?);
                out.write_all(MAGIC)?;
                out.write_all(&CLIP_VERSION.to_le_bytes())?;
                out.write_all(&header.width.to_le_bytes())?;
                out.write_all(&header.height.to_le_bytes())?;
                out.write_all(&header.frame_count.to_le_bytes())?;
                out.write_all(&[header.has_alpha as u8, 0, 0, 0])?;
                out.write_all(&header.params_hash.to_le_bytes())?;
                out.write_all(&header.duration_ms.to_le_bytes())?;
                let base = HEADER_LEN + INDEX_ENTRY_LEN * self.entries.len() as u64;
                for (off, len, pts) in &self.entries {
                    out.write_all(&(base + off).to_le_bytes())?;
                    out.write_all(&len.to_le_bytes())?;
                    out.write_all(&pts.to_le_bytes())?;
                }
                let mut payload = File::open(&self.payload_path)?;
                std::io::copy(&mut payload, &mut out)?;
                out.flush()?;
                out.get_ref().sync_all()?;
            }
            std::fs::rename(&tmp, &self.final_path)?;
            Ok(header)
        })();
        let _ = std::fs::remove_file(&self.payload_path);
        if result.is_err() {
            let _ = std::fs::remove_file(self.final_path.with_extension("clip.tmp"));
        }
        result
    }
}

/// Random-access clip reader. Not thread-safe; open one per thread.
pub struct ClipReader {
    file: BufReader<File>,
    pub header: ClipHeader,
    pub index: Vec<IndexEntry>,
    scratch: Vec<u8>,
}

fn rd_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn rd_u64(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

/// Read only the header (cheap validity / cache-staleness check).
pub fn read_header(path: &Path) -> Result<ClipHeader, ClipError> {
    let mut f = File::open(path)?;
    let mut h = [0u8; HEADER_LEN as usize];
    f.read_exact(&mut h)?;
    parse_header(&h)
}

fn parse_header(h: &[u8]) -> Result<ClipHeader, ClipError> {
    if &h[0..8] != MAGIC {
        return Err(ClipError::BadMagic);
    }
    let version = rd_u32(h, 8);
    if version != CLIP_VERSION {
        return Err(ClipError::Version(version));
    }
    let header = ClipHeader {
        width: rd_u32(h, 12),
        height: rd_u32(h, 16),
        frame_count: rd_u32(h, 20),
        has_alpha: h[24] != 0,
        params_hash: rd_u64(h, 28),
        duration_ms: rd_u64(h, 36),
    };
    if header.width == 0 || header.height == 0 || header.width > 8192 || header.height > 8192 {
        return Err(ClipError::Corrupt("bad dimensions".into()));
    }
    if header.frame_count == 0 {
        return Err(ClipError::Empty);
    }
    Ok(header)
}

impl ClipReader {
    pub fn open(path: &Path) -> Result<Self, ClipError> {
        let mut file = BufReader::new(File::open(path)?);
        let mut h = [0u8; HEADER_LEN as usize];
        file.read_exact(&mut h)?;
        let header = parse_header(&h)?;
        let file_len = file.get_ref().metadata()?.len();
        let mut idx = vec![0u8; (INDEX_ENTRY_LEN * header.frame_count as u64) as usize];
        file.read_exact(&mut idx)?;
        let index: Vec<IndexEntry> = idx
            .as_chunks::<{ INDEX_ENTRY_LEN as usize }>()
            .0
            .iter()
            .map(|c| IndexEntry {
                offset: rd_u64(c, 0),
                len: rd_u32(c, 8),
                pts_ms: rd_u32(c, 12),
            })
            .collect();
        for e in &index {
            if e.offset + e.len as u64 > file_len {
                return Err(ClipError::Corrupt("index points past end of file".into()));
            }
        }
        Ok(Self {
            file,
            header,
            index,
            scratch: Vec::new(),
        })
    }

    pub fn frame_len(&self) -> usize {
        (self.header.width * self.header.height * 4) as usize
    }

    /// Decompress frame `i` into `out` (resized to width*height*4).
    pub fn read_frame(&mut self, i: usize, out: &mut Vec<u8>) -> Result<(), ClipError> {
        let e = *self
            .index
            .get(i)
            .ok_or_else(|| ClipError::Corrupt(format!("frame {i} out of range")))?;
        self.scratch.resize(e.len as usize, 0);
        self.file.seek(SeekFrom::Start(e.offset))?;
        self.file.read_exact(&mut self.scratch)?;
        let n = self.frame_len();
        out.resize(n, 0);
        let written = lz4_flex::block::decompress_into(&self.scratch, out)
            .map_err(|e| ClipError::Corrupt(e.to_string()))?;
        if written != n {
            return Err(ClipError::FrameSize);
        }
        Ok(())
    }

    /// Decompressed size of all frames.
    pub fn total_decoded_bytes(&self) -> u64 {
        self.frame_len() as u64 * self.header.frame_count as u64
    }

    pub fn pts(&self) -> Vec<u32> {
        self.index.iter().map(|e| e.pts_ms).collect()
    }
}

/// Which frame to show `elapsed_ms` of real time after playback started.
/// Returns None once a non-looping clip has finished.
pub fn frame_at(
    pts: &[u32],
    duration_ms: u64,
    elapsed_ms: u64,
    speed: f32,
    looping: bool,
) -> Option<usize> {
    if pts.is_empty() {
        return None;
    }
    if pts.len() == 1 {
        return Some(0);
    }
    let clip_t = (elapsed_ms as f64 * speed.max(0.01) as f64) as u64;
    let dur = duration_ms.max(1);
    let t = if looping {
        clip_t % dur
    } else if clip_t >= dur {
        return None;
    } else {
        clip_t
    };
    // Last frame whose pts <= t.
    let i = pts.partition_point(|&p| (p as u64) <= t);
    Some(i.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32, v: u8, a: u8) -> Vec<u8> {
        (0..w * h).flat_map(|_| [v, v / 2, 255 - v, a]).collect()
    }

    #[test]
    fn write_read_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.clip");
        let mut w = ClipWriter::create(&p, 4, 3, 0xDEAD).unwrap();
        for i in 0..5u32 {
            w.push(&frame(4, 3, i as u8 * 40, 255), i * 100).unwrap();
        }
        let h = w.finish(500).unwrap();
        assert_eq!(h.frame_count, 5);
        assert!(!h.has_alpha);
        assert!(!dir.path().join("a.clip.payload.tmp").exists());

        let mut r = ClipReader::open(&p).unwrap();
        assert_eq!(r.header, h);
        assert_eq!(r.header.params_hash, 0xDEAD);
        assert_eq!(r.pts(), vec![0, 100, 200, 300, 400]);
        let mut buf = Vec::new();
        for i in (0..5).rev() {
            r.read_frame(i, &mut buf).unwrap();
            assert_eq!(buf, frame(4, 3, i as u8 * 40, 255));
        }
        assert_eq!(read_header(&p).unwrap(), h);
    }

    #[test]
    fn detects_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.clip");
        let mut w = ClipWriter::create(&p, 2, 2, 0).unwrap();
        w.push(&frame(2, 2, 10, 0), 0).unwrap();
        assert!(w.finish(0).unwrap().has_alpha);
    }

    #[test]
    fn rejects_wrong_size_and_empty() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.clip");
        let mut w = ClipWriter::create(&p, 2, 2, 0).unwrap();
        assert!(matches!(w.push(&[0; 3], 0), Err(ClipError::FrameSize)));
        assert!(matches!(w.finish(0), Err(ClipError::Empty)));
        assert!(!p.exists());
    }

    #[test]
    fn rejects_garbage_and_truncated() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("bad.clip");
        std::fs::write(&p, b"hello world, definitely not a clip file at all....").unwrap();
        assert!(matches!(ClipReader::open(&p), Err(ClipError::BadMagic)));

        let p2 = dir.path().join("t.clip");
        let mut w = ClipWriter::create(&p2, 8, 8, 0).unwrap();
        w.push(&frame(8, 8, 1, 255), 0).unwrap();
        w.push(&frame(8, 8, 2, 255), 50).unwrap();
        w.finish(100).unwrap();
        let bytes = std::fs::read(&p2).unwrap();
        std::fs::write(&p2, &bytes[..bytes.len() - 10]).unwrap();
        assert!(ClipReader::open(&p2).is_err());
    }

    #[test]
    fn timing_with_speed_and_loop() {
        let pts = [0, 100, 200, 300];
        assert_eq!(frame_at(&pts, 400, 0, 1.0, true), Some(0));
        assert_eq!(frame_at(&pts, 400, 150, 1.0, true), Some(1));
        assert_eq!(frame_at(&pts, 400, 399, 1.0, true), Some(3));
        assert_eq!(frame_at(&pts, 400, 450, 1.0, true), Some(0));
        // 2x speed: 150 ms real = 300 ms clip.
        assert_eq!(frame_at(&pts, 400, 150, 2.0, true), Some(3));
        // 0.5x: 399 ms real = 199 ms clip.
        assert_eq!(frame_at(&pts, 400, 399, 0.5, true), Some(1));
        // Non-looping ends.
        assert_eq!(frame_at(&pts, 400, 400, 1.0, false), None);
        assert_eq!(frame_at(&pts, 400, 399, 1.0, false), Some(3));
        // Still image.
        assert_eq!(frame_at(&[0], 0, 99999, 1.0, false), Some(0));
    }
}
