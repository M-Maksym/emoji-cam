//! Video import through the OS decoder (AVFoundation on macOS, Media Foundation on Windows).
#![cfg(any(target_os = "macos", windows))]

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use fast_image_resize::Resizer;
use memecam::config::LibraryConfig;
use memecam::frame::RgbFrame;
use memecam::memes::clip::ClipReader;
use memecam::memes::decode;
use memecam::memes::model::{ChromaKey, Meme, MemeKind, VideoOptions};
use memecam::memes::{import, LibraryPaths};
use memecam::pipeline::capture::{CameraSource, FileSource};

/// Windows Server CI images may lack Media Foundation ("Server Media Foundation" feature).
fn decoder_available() -> bool {
    #[cfg(windows)]
    {
        if !memecam::memes::decode::mf::media_foundation_available() {
            eprintln!("SKIP: Media Foundation not installed");
            return false;
        }
    }
    true
}

fn video() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/green_square.mp4")
}

#[test]
fn probe_and_decode_mp4() {
    if !decoder_available() {
        return;
    }
    let dec = decode::system_decoder().expect("decoder");
    let meta = dec.probe(&video()).unwrap();
    assert_eq!((meta.width, meta.height), (640, 360));
    assert!(
        (2900..=3100).contains(&meta.duration_ms),
        "{}",
        meta.duration_ms
    );
    let mut n = 0;
    let mut first_px = [0u8; 4];
    dec.decode(&video(), 1000, Some(2000), &mut |pts, rgba, w, _h| {
        assert!((1000..2000).contains(&pts), "pts {pts}");
        if n == 0 {
            first_px.copy_from_slice(&rgba[..4]);
            assert_eq!(w, 640);
        }
        n += 1;
        true
    })
    .unwrap();
    assert!((25..=31).contains(&n), "frames in 1 s: {n}");
    // Top-left pixel is green.
    assert!(first_px[1] > 200 && first_px[0] < 40, "{first_px:?}");
}

#[test]
fn import_video_with_trim_and_chroma() {
    if !decoder_available() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let paths = LibraryPaths::new(tmp.path());
    paths.ensure().unwrap();
    let template = Meme {
        video: Some(VideoOptions {
            trim_start_ms: 500,
            trim_end_ms: 2500,
            speed: 1.0,
            chroma_key: Some(ChromaKey {
                color: [0, 255, 0],
                tolerance: 0.3,
                softness: 0.05,
            }),
        }),
        ..Default::default()
    };
    let m = import::add_file(
        &video(),
        Some(template),
        &paths,
        &LibraryConfig::default(),
        &AtomicBool::new(false),
        &mut Resizer::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(m.kind, MemeKind::Video);
    assert!(m.media.has_alpha);
    assert!(
        (1900..=2100).contains(&m.media.clip_duration_ms),
        "{}",
        m.media.clip_duration_ms
    );
    // 15 fps cap → ~30 frames for 2 s.
    assert!(
        (26..=32).contains(&m.media.frame_count),
        "{}",
        m.media.frame_count
    );
    assert!(paths.timeline(m.id).exists());
    assert!(paths.source_preview(m.id).exists());
    let mut r = ClipReader::open(&paths.clip(m.id)).unwrap();
    let mut buf = Vec::new();
    r.read_frame(0, &mut buf).unwrap();
    assert_eq!(buf[3], 0, "green background must be keyed out");
}

#[test]
fn file_source_plays_video() {
    if !decoder_available() {
        return;
    }
    let mut src = FileSource::open(&video(), 1280).unwrap().non_realtime();
    assert!(src.frame_count() > 60);
    let mut f = RgbFrame::default();
    src.read(&mut f).unwrap();
    assert_eq!((f.width, f.height), (640, 360));
}
