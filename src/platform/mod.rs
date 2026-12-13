//! Platform specifics: data/asset paths, virtual camera installation, shell helpers.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
pub mod windows;

use std::io::Write;
use std::path::{Path, PathBuf};

/// `%APPDATA%\MemeCam` / `~/Library/Application Support/MemeCam`.
/// Overridable with `MEMECAM_DATA_DIR` (tests, portable mode).
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("MEMECAM_DATA_DIR") {
        return PathBuf::from(p);
    }
    // Portable mode: a `portable.txt` next to the exe keeps data beside it.
    if let Some(dir) = exe_dir() {
        if dir.join("portable.txt").exists() {
            return dir.join("data");
        }
    }
    directories::BaseDirs::new()
        .map(|b| b.config_dir().join("MemeCam"))
        .unwrap_or_else(|| PathBuf::from("MemeCamData"))
}

pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

/// Directory with `models/`, `default_memes/`, `ui/`.
pub fn assets_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("MEMECAM_ASSETS_DIR") {
        return PathBuf::from(p);
    }
    let mut candidates = Vec::new();
    if let Some(dir) = exe_dir() {
        candidates.push(dir.join("assets"));
        // macOS .app bundle: Contents/MacOS/memecam → Contents/Resources/assets
        candidates.push(dir.join("../Resources/assets"));
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"));
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets"));
    }
    candidates
        .iter()
        .find(|p| p.join("default_memes").is_dir() || p.join("models").is_dir())
        .cloned()
        .unwrap_or_else(|| {
            candidates
                .last()
                .cloned()
                .unwrap_or_else(|| PathBuf::from("assets"))
        })
}

/// Write to `path.tmp`, fsync, then rename over `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VirtualCamStatus {
    /// macOS: preview only.
    NotSupported,
    Installed,
    NotInstalled,
    /// `memecam_cam.dll` is missing next to the exe.
    DllMissing,
}

pub fn virtual_camera_status() -> VirtualCamStatus {
    #[cfg(windows)]
    {
        windows::virtual_camera_status()
    }
    #[cfg(not(windows))]
    {
        VirtualCamStatus::NotSupported
    }
}

/// Register the DirectShow filter (UAC prompt). No-op elsewhere.
pub fn install_virtual_camera() -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        windows::register_filter(true)
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("virtual camera is only available on Windows")
    }
}

/// Open a folder / select a file in Explorer / Finder.
pub fn reveal_in_file_manager(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(windows)]
    {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path.as_os_str());
        let _ = std::process::Command::new("explorer").arg(arg).spawn();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(path.parent().unwrap_or(path))
            .spawn();
    }
}

pub fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(windows)]
    {
        windows::open_url(url);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// Ask the OS for camera access early (macOS shows the permission prompt).
pub fn request_camera_permission() {
    #[cfg(target_os = "macos")]
    macos::request_camera_permission();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a").join("f.txt");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        assert!(!dir.path().join("a").join("f.txt.tmp").exists());
    }

    #[test]
    fn assets_dir_found_in_repo() {
        let a = assets_dir();
        assert!(a.ends_with("assets"));
    }
}
