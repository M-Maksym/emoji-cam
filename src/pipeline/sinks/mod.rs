//! Destinations for composited frames.

pub mod preview;
#[cfg(windows)]
pub mod softcam;

use crate::frame::RgbFrame;

pub trait VideoSink: Send {
    fn name(&self) -> &str;
    fn send(&mut self, frame: &RgbFrame);
}
