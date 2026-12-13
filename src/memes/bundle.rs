//! `.memecam` bundles: a zip with `library.json` and the original media files,
//! used to move a meme library between computers.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::Context;
use uuid::Uuid;
use zip::write::SimpleFileOptions;

use super::model::{LibraryFile, Meme, LIBRARY_VERSION};
use super::MemeLibrary;

pub const EXTENSION: &str = "memecam";

/// Write all memes (settings + original files) into a bundle.
pub fn export(lib: &MemeLibrary, out: &Path) -> anyhow::Result<usize> {
    let tmp = out.with_extension("memecam.tmp");
    let file = std::fs::File::create(&tmp).with_context(|| format!("create {}", tmp.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut exported = Vec::new();
    for m in &lib.memes {
        let src = lib.paths.file(m);
        if !src.is_file() {
            tracing::warn!("export: skipping '{}' (file missing)", m.name);
            continue;
        }
        zip.start_file(format!("files/{}", m.file), stored)?;
        let mut f = std::fs::File::open(&src)?;
        std::io::copy(&mut f, &mut zip)?;
        exported.push(m.clone());
    }
    let json = LibraryFile {
        version: LIBRARY_VERSION,
        memes: exported.clone(),
    }
    .to_json()?;
    zip.start_file("library.json", deflated)?;
    zip.write_all(json.as_bytes())?;
    zip.finish()?.sync_all()?;
    std::fs::rename(&tmp, out)?;
    Ok(exported.len())
}

/// A meme extracted from a bundle, waiting to be imported.
pub struct Incoming {
    pub meme: Meme,
    pub file: PathBuf,
}

/// Unpack a bundle into `incoming_dir`. Memes whose file hash already exists in
/// `existing_hashes` are skipped (merge mode). Returns memes to import.
pub fn unpack(
    bundle: &Path,
    incoming_dir: &Path,
    skip_hash: &dyn Fn(&str) -> bool,
) -> anyhow::Result<(Vec<Incoming>, usize)> {
    let file = std::fs::File::open(bundle).with_context(|| format!("open {}", bundle.display()))?;
    let mut zip = zip::ZipArchive::new(file).context("файл не є бібліотекою MemeCam")?;
    let lib = {
        let mut entry = zip
            .by_name("library.json")
            .context("у файлі немає library.json")?;
        let mut text = String::new();
        entry.read_to_string(&mut text)?;
        LibraryFile::from_json(&text)?
    };
    std::fs::create_dir_all(incoming_dir)?;
    let mut out = Vec::new();
    let mut skipped = 0;
    for mut m in lib.memes {
        if skip_hash(&m.file_hash) {
            skipped += 1;
            continue;
        }
        // Only plain file names are accepted (no path traversal).
        let name = Path::new(&m.file)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() || name != m.file {
            tracing::warn!("bundle: bad file name {:?}", m.file);
            continue;
        }
        let mut entry = match zip.by_name(&format!("files/{name}")) {
            Ok(e) => e,
            Err(_) => {
                tracing::warn!("bundle: file for '{}' missing", m.name);
                continue;
            }
        };
        let ext = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin");
        let dest = incoming_dir.join(format!("{}.{}", Uuid::new_v4(), ext));
        let mut f = std::fs::File::create(&dest)?;
        std::io::copy(&mut entry, &mut f)?;
        m.builtin = false;
        out.push(Incoming {
            meme: m,
            file: dest,
        });
    }
    Ok((out, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::Emotion;
    use crate::memes::model::Trigger;

    #[test]
    fn export_unpack_roundtrip_and_dedupe() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = MemeLibrary::open(&dir.path().join("a")).unwrap();
        let m = Meme {
            name: "smile".into(),
            file: "x.png".into(),
            file_hash: "h1".into(),
            triggers: vec![Trigger::Emotion {
                emotion: Emotion::Happy,
                min_confidence: 0.6,
            }],
            hotkey: Some("Ctrl+2".into()),
            ..Default::default()
        };
        std::fs::write(lib.paths.files.join("x.png"), b"pngdata").unwrap();
        lib.upsert(m.clone());
        let bundle = dir.path().join("lib.memecam");
        assert_eq!(export(&lib, &bundle).unwrap(), 1);

        let incoming = dir.path().join("in");
        let (items, skipped) = unpack(&bundle, &incoming, &|_| false).unwrap();
        assert_eq!((items.len(), skipped), (1, 0));
        assert_eq!(items[0].meme.triggers, m.triggers);
        assert_eq!(items[0].meme.hotkey, m.hotkey);
        assert_eq!(std::fs::read(&items[0].file).unwrap(), b"pngdata");

        let (items, skipped) = unpack(&bundle, &incoming, &|h| h == "h1").unwrap();
        assert_eq!((items.len(), skipped), (0, 1));
    }

    #[test]
    fn rejects_non_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.memecam");
        std::fs::write(&p, b"nope").unwrap();
        assert!(unpack(&p, dir.path(), &|_| false).is_err());
    }
}
