//! Build script.
//!
//! Windows (MSVC):
//! * builds `memecam_cam.dll` (softcam DirectShow filter) with CMake from a
//!   patched copy of `third_party/softcam/src` — the camera name, CLSID and
//!   shared-memory names are changed so MemeCam never collides with other
//!   softcam-based apps; the vendored sources stay untouched;
//! * delay-loads Media Foundation DLLs (missing on Windows N/KN editions);
//! * embeds the icon and version resource.
//!
//! Set `MEMECAM_SKIP_SOFTCAM=1` to skip the DLL build (e.g. `cargo check`).

use std::path::{Path, PathBuf};

/// Must match `CAMERA_CLSID` in src/platform/windows.rs:
/// {4516B99E-4D7E-4F8E-817A-DE363C576C2A}
const CLSID_BYTES: &str =
    "0x4516b99e, 0x4d7e, 0x4f8e, 0x81, 0x7a, 0xde, 0x36, 0x3c, 0x57, 0x6c, 0x2a";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=third_party/softcam");
    println!("cargo:rerun-if-changed=third_party/softcam_build");
    println!("cargo:rerun-if-changed=packaging/windows/memecam.rc");
    println!("cargo:rerun-if-env-changed=MEMECAM_SKIP_SOFTCAM");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        windows_build();
    }
    if target_os == "macos" {
        macos_build();
    }
}

/// ONNX Runtime's static library (CoreML parts) uses `@available`, which needs
/// `___isPlatformVersionAtLeast` from clang's compiler-rt; rustc does not
/// always pull that in, so link it explicitly.
fn macos_build() {
    let out = std::process::Command::new("xcrun")
        .args(["clang", "--print-resource-dir"])
        .output();
    if let Ok(o) = out {
        let dir = String::from_utf8_lossy(&o.stdout).trim().to_string();
        let darwin = Path::new(&dir).join("lib").join("darwin");
        if darwin.join("libclang_rt.osx.a").exists() {
            println!("cargo:rustc-link-search=native={}", darwin.display());
            println!("cargo:rustc-link-lib=static=clang_rt.osx");
        }
    }
}

fn windows_build() {
    // Media Foundation may be absent (Windows N/KN): load lazily, check first.
    for dll in ["mfplat.dll", "mfreadwrite.dll", "mf.dll"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");

    let host = std::env::var("HOST").unwrap_or_default();
    if !host.contains("windows") {
        // Cross-checking from macOS/Linux: no MSVC toolchain for C++/rc.
        println!("cargo:warning=not on a Windows host: skipping softcam and resources");
        return;
    }

    embed_resource::compile("packaging/windows/memecam.rc", embed_resource::NONE)
        .manifest_optional()
        .unwrap_or_else(|e| println!("cargo:warning=resource compile failed: {e}"));

    if std::env::var_os("MEMECAM_SKIP_SOFTCAM").is_some() {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let src = out.join("softcam_src");
    let _ = std::fs::remove_dir_all(&src);
    copy_dir(Path::new("third_party/softcam/src"), &src).expect("copy softcam sources");

    patch(
        &src.join("softcam/softcam.cpp"),
        &[
            (
                "0xaef3b972, 0x5fa5, 0x4647, 0x95, 0x71, 0x35, 0x8e, 0xb4, 0x72, 0xbc, 0x9e",
                CLSID_BYTES,
            ),
            ("L\"DirectShow Softcam\"", "L\"MemeCam\""),
        ],
    );
    patch(
        &src.join("softcamcore/FrameBuffer.cpp"),
        &[("\"DirectShow Softcam/", "\"MemeCam/")],
    );
    patch(
        &src.join("softcamcore/DShowSoftcam.cpp"),
        &[("L\"DirectShow Softcam Stream\"", "L\"MemeCam Stream\"")],
    );

    let dst = cmake::Config::new("third_party/softcam_build")
        .define("SOFTCAM_SRC", src.to_string_lossy().replace('\\', "/"))
        .profile("Release")
        .build();

    let dll = dst.join("bin").join("memecam_cam.dll");
    // Place the DLL next to the executable (target/<profile>/). OUT_DIR is
    // target/<profile>/build/memecam-<hash>/out in the old Cargo layout and
    // target/<profile>/build/memecam/<hash>/out in the new one, so look for
    // the `build` directory instead of counting levels.
    let profile_dir = out
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(Path::parent)
        .expect("target profile dir")
        .to_path_buf();
    std::fs::copy(&dll, profile_dir.join("memecam_cam.dll")).expect("copy memecam_cam.dll");
}

fn patch(file: &Path, replacements: &[(&str, &str)]) {
    let mut text =
        std::fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
    for (from, to) in replacements {
        assert!(
            text.contains(from),
            "softcam patch target {from:?} not found in {} (upstream changed?)",
            file.display()
        );
        text = text.replace(from, to);
    }
    std::fs::write(file, text).expect("write patched file");
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let p = e.path();
        let t = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &t)?;
        } else {
            std::fs::copy(&p, &t)?;
        }
    }
    Ok(())
}
