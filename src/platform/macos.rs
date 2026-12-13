//! macOS: no virtual camera (would need a signed CoreMediaIO extension);
//! only the camera permission request lives here.

pub fn request_camera_permission() {
    nokhwa::nokhwa_initialize(|granted| {
        if granted {
            tracing::info!("camera permission granted");
        } else {
            tracing::warn!("camera permission denied — enable it in System Settings → Privacy & Security → Camera");
        }
    });
}
