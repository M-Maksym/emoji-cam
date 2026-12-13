//! Hands composited frames to the UI (at most ~30 fps, only when visible).

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::VideoSink;
use crate::frame::RgbFrame;
use crate::pipeline::Shared;

pub struct PreviewSink {
    shared: Arc<Shared>,
    last: Option<Instant>,
    /// Previously published frame; reused once the UI drops its reference.
    spare: Option<Arc<RgbFrame>>,
}

const MIN_INTERVAL: Duration = Duration::from_millis(32);

impl PreviewSink {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            last: None,
            spare: None,
        }
    }
}

impl VideoSink for PreviewSink {
    fn name(&self) -> &str {
        "preview"
    }

    fn send(&mut self, frame: &RgbFrame) {
        if !self.shared.preview_wanted.load(Ordering::Relaxed) {
            return;
        }
        let now = Instant::now();
        if self
            .last
            .map(|t| now.duration_since(t) < MIN_INTERVAL)
            .unwrap_or(false)
        {
            return;
        }
        self.last = Some(now);
        let mut next = self.spare.take().unwrap_or_default();
        match Arc::get_mut(&mut next) {
            Some(f) => {
                f.reshape(frame.width, frame.height);
                f.data.copy_from_slice(&frame.data);
            }
            None => next = Arc::new(frame.clone()),
        }
        self.spare = self.shared.preview.lock().replace(next);
        self.shared.preview_seq.fetch_add(1, Ordering::Relaxed);
        self.shared.request_repaint();
    }
}
