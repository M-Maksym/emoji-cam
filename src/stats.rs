//! Per-stage timing statistics (logged every 10 s) and FPS counters.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

#[derive(Default)]
struct Inner {
    stages: BTreeMap<&'static str, (u64, u64, u64)>, // total µs, count, max µs
    last_log: Option<Instant>,
    out_fps: f32,
    det_fps: f32,
    cpu_pct: f32,
    mem_mb: f32,
}

#[derive(Default)]
pub struct Stats {
    inner: Mutex<Inner>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StatsView {
    pub out_fps: f32,
    pub det_fps: f32,
    pub cpu_pct: f32,
    pub mem_mb: f32,
}

pub const LOG_INTERVAL: Duration = Duration::from_secs(10);

impl Stats {
    pub fn record(&self, stage: &'static str, d: Duration) {
        let us = d.as_micros() as u64;
        let mut g = self.inner.lock();
        let e = g.stages.entry(stage).or_insert((0, 0, 0));
        e.0 += us;
        e.1 += 1;
        e.2 = e.2.max(us);
    }

    /// Time a closure.
    pub fn time<R>(&self, stage: &'static str, f: impl FnOnce() -> R) -> R {
        let t = Instant::now();
        let r = f();
        self.record(stage, t.elapsed());
        r
    }

    pub fn set_out_fps(&self, v: f32) {
        self.inner.lock().out_fps = v;
    }
    pub fn set_det_fps(&self, v: f32) {
        self.inner.lock().det_fps = v;
    }
    pub fn set_process(&self, cpu_pct: f32, mem_mb: f32) {
        let mut g = self.inner.lock();
        g.cpu_pct = cpu_pct;
        g.mem_mb = mem_mb;
    }

    pub fn view(&self) -> StatsView {
        let g = self.inner.lock();
        StatsView {
            out_fps: g.out_fps,
            det_fps: g.det_fps,
            cpu_pct: g.cpu_pct,
            mem_mb: g.mem_mb,
        }
    }

    /// Average time per stage in ms (since last log).
    pub fn averages(&self) -> Vec<(&'static str, f64, f64, u64)> {
        let g = self.inner.lock();
        g.stages
            .iter()
            .map(|(k, (tot, n, max))| {
                (
                    *k,
                    *tot as f64 / (*n).max(1) as f64 / 1000.0,
                    *max as f64 / 1000.0,
                    *n,
                )
            })
            .collect()
    }

    /// Log averages every [`LOG_INTERVAL`] and reset the counters.
    pub fn maybe_log(&self) {
        let mut g = self.inner.lock();
        let now = Instant::now();
        let due = g
            .last_log
            .map(|t| now.duration_since(t) >= LOG_INTERVAL)
            .unwrap_or(true);
        if !due {
            return;
        }
        if g.last_log.is_some() && !g.stages.is_empty() {
            let parts: Vec<String> = g
                .stages
                .iter()
                .map(|(k, (tot, n, max))| {
                    format!(
                        "{k}={:.2}ms(max {:.1}, n={n})",
                        *tot as f64 / (*n).max(1) as f64 / 1000.0,
                        *max as f64 / 1000.0
                    )
                })
                .collect();
            tracing::info!(
                "perf: out {:.1} fps, det {:.1} Hz, cpu {:.0}%, rss {:.0} MB | {}",
                g.out_fps,
                g.det_fps,
                g.cpu_pct,
                g.mem_mb,
                parts.join(" ")
            );
        }
        g.stages.clear();
        g.last_log = Some(now);
    }
}

/// Rolling FPS over ~1 s windows.
pub struct FpsCounter {
    frames: u32,
    since: Instant,
    value: f32,
}

impl Default for FpsCounter {
    fn default() -> Self {
        Self {
            frames: 0,
            since: Instant::now(),
            value: 0.0,
        }
    }
}

impl FpsCounter {
    pub fn tick(&mut self) -> f32 {
        self.frames += 1;
        let el = self.since.elapsed();
        if el >= Duration::from_secs(1) {
            self.value = self.frames as f32 / el.as_secs_f32();
            self.frames = 0;
            self.since = Instant::now();
        }
        self.value
    }
    pub fn value(&self) -> f32 {
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages() {
        let s = Stats::default();
        s.record("a", Duration::from_millis(2));
        s.record("a", Duration::from_millis(4));
        let av = s.averages();
        assert_eq!(av.len(), 1);
        assert!((av[0].1 - 3.0).abs() < 0.01);
        assert!((av[0].2 - 4.0).abs() < 0.01);
    }
}
