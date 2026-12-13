//! Print resident memory after loading each model: `cargo run --release --example mem_probe`
fn rss() -> f64 {
    let mut s = sysinfo::System::new();
    let pid = sysinfo::get_current_pid().unwrap();
    s.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    s.process(pid)
        .map(|p| p.memory() as f64 / 1048576.0)
        .unwrap_or(0.0)
}
fn main() -> anyhow::Result<()> {
    let dir = memecam::detect::models_dir();
    println!("start            {:.0} MB", rss());
    let _f = memecam::detect::face::FaceDetector::load(&dir)?;
    println!("+ yunet          {:.0} MB", rss());
    let _e = memecam::detect::emotion::EmotionClassifier::load(&dir)?;
    println!("+ ferplus        {:.0} MB", rss());
    let _h = memecam::detect::hands::HandTracker::load(&dir)?;
    println!("+ palm+landmark  {:.0} MB", rss());
    Ok(())
}
