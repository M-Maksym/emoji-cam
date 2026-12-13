//! Windows virtual camera output through softcam (`memecam_cam.dll`).
//!
//! The DLL is loaded at runtime so the app still starts (preview only) when
//! it is missing. Softcam expects top-down 24-bit **BGR** frames whose size
//! matches `scCreateCamera`.

use std::ffi::c_void;

use libloading::{Library, Symbol};

use super::VideoSink;
use crate::frame::RgbFrame;

type ScCreateCamera = unsafe extern "C" fn(width: i32, height: i32, framerate: f32) -> *mut c_void;
type ScDeleteCamera = unsafe extern "C" fn(cam: *mut c_void);
type ScSendFrame = unsafe extern "C" fn(cam: *mut c_void, image_bits: *const c_void);
type ScIsConnected = unsafe extern "C" fn(cam: *mut c_void) -> bool;

pub struct SoftcamSink {
    // Field order matters: `cam` must be deleted before the library unloads.
    cam: *mut c_void,
    delete: ScDeleteCamera,
    send: ScSendFrame,
    is_connected: ScIsConnected,
    width: u32,
    height: u32,
    bgr: Vec<u8>,
    _lib: Library,
}

// The camera handle is only used from the compositor thread that owns the sink.
unsafe impl Send for SoftcamSink {}

impl SoftcamSink {
    pub fn open(width: u32, height: u32) -> anyhow::Result<Self> {
        let path = crate::platform::windows::camera_dll_path()
            .ok_or_else(|| anyhow::anyhow!("no exe dir"))?;
        unsafe {
            let lib =
                Library::new(&path).map_err(|e| anyhow::anyhow!("load {}: {e}", path.display()))?;
            let create: Symbol<ScCreateCamera> = lib.get(b"scCreateCamera\0")?;
            let delete: Symbol<ScDeleteCamera> = lib.get(b"scDeleteCamera\0")?;
            let send: Symbol<ScSendFrame> = lib.get(b"scSendFrame\0")?;
            let is_connected: Symbol<ScIsConnected> = lib.get(b"scIsConnected\0")?;
            let (create, delete, send, is_connected) = (*create, *delete, *send, *is_connected);
            // framerate 0 = no pacing inside scSendFrame; the compositor paces frames.
            let cam = create(width as i32, height as i32, 0.0);
            if cam.is_null() {
                anyhow::bail!("scCreateCamera failed (another MemeCam instance running?)");
            }
            Ok(Self {
                cam,
                delete,
                send,
                is_connected,
                width,
                height,
                bgr: vec![0; (width * height * 3) as usize],
                _lib: lib,
            })
        }
    }

    pub fn connected(&self) -> bool {
        unsafe { (self.is_connected)(self.cam) }
    }
}

impl VideoSink for SoftcamSink {
    fn name(&self) -> &str {
        "softcam"
    }

    fn send(&mut self, frame: &RgbFrame) {
        if frame.width != self.width || frame.height != self.height {
            return;
        }
        for (s, d) in frame
            .data
            .as_chunks::<3>()
            .0
            .iter()
            .zip(self.bgr.as_chunks_mut::<3>().0.iter_mut())
        {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
        }
        unsafe { (self.send)(self.cam, self.bgr.as_ptr() as *const c_void) }
    }
}

impl Drop for SoftcamSink {
    fn drop(&mut self) {
        unsafe { (self.delete)(self.cam) }
    }
}
