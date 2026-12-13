//! Windows: DirectShow filter registration (regsvr32 with UAC) and checks.

use std::path::PathBuf;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::VirtualCamStatus;

/// Must match the GUID patched into softcam in build.rs.
pub const CAMERA_CLSID: &str = "{4516B99E-4D7E-4F8E-817A-DE363C576C2A}";
pub const CAMERA_DLL: &str = "memecam_cam.dll";

pub fn camera_dll_path() -> Option<PathBuf> {
    super::exe_dir().map(|d| d.join(CAMERA_DLL))
}

pub fn filter_registered() -> bool {
    let key = HSTRING::from(format!("CLSID\\{CAMERA_CLSID}\\InprocServer32"));
    let mut hkey = HKEY::default();
    unsafe {
        let ok = RegOpenKeyExW(HKEY_CLASSES_ROOT, &key, None, KEY_READ, &mut hkey).is_ok();
        if ok {
            let _ = RegCloseKey(hkey);
        }
        ok
    }
}

pub fn virtual_camera_status() -> VirtualCamStatus {
    match camera_dll_path() {
        Some(p) if p.is_file() => {
            if filter_registered() {
                VirtualCamStatus::Installed
            } else {
                VirtualCamStatus::NotInstalled
            }
        }
        _ => VirtualCamStatus::DllMissing,
    }
}

/// Run `regsvr32 /s memecam_cam.dll` elevated (UAC prompt).
pub fn register_filter(install: bool) -> anyhow::Result<()> {
    let dll = camera_dll_path().ok_or_else(|| anyhow::anyhow!("cannot locate exe directory"))?;
    if !dll.is_file() {
        anyhow::bail!("{} not found", dll.display());
    }
    let params = if install {
        format!("/s \"{}\"", dll.display())
    } else {
        format!("/u /s \"{}\"", dll.display())
    };
    let verb = HSTRING::from("runas");
    let file = HSTRING::from("regsvr32.exe");
    let params = HSTRING::from(params);
    let r = unsafe {
        ShellExecuteW(
            Some(HWND::default()),
            &verb,
            &file,
            &params,
            PCWSTR::null(),
            SW_HIDE,
        )
    };
    // ShellExecute returns a value > 32 on success.
    if (r.0 as isize) <= 32 {
        anyhow::bail!("regsvr32 could not be started (code {})", r.0 as isize);
    }
    Ok(())
}

pub fn open_url(url: &str) {
    let verb = HSTRING::from("open");
    let file = HSTRING::from(url);
    unsafe {
        let _ = ShellExecuteW(
            Some(HWND::default()),
            &verb,
            &file,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}
