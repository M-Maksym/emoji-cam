#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! MemeCam entry point.
//!
//! ```text
//! memecam                     # camera
//! memecam --input test.mp4    # video file / image / folder of images instead of a camera
//! memecam --bench-overlay     # headless compositor/selector benchmark, prints timings
//! ```

use std::path::PathBuf;

use anyhow::Context;
use memecam::app::{AppInit, MemeCamApp};
use memecam::config::Config;
use memecam::memes::MemeLibrary;
use memecam::platform;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

struct Args {
    input: Option<PathBuf>,
    bench_overlay: bool,
}

fn parse_args() -> anyhow::Result<Args> {
    let mut args = Args {
        input: None,
        bench_overlay: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--input" | "-i" => {
                args.input = Some(PathBuf::from(it.next().context("--input needs a path")?))
            }
            "--bench-overlay" => args.bench_overlay = true,
            "--help" | "-h" => {
                println!("memecam [--input <video|image|folder>] [--bench-overlay]");
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    Ok(args)
}

fn init_logging(data_dir: &std::path::Path) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let filter = EnvFilter::try_from_env("MEMECAM_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,ort=warn,wgpu=warn,eframe=warn,egui_glow=warn"));
    let logs = data_dir.join("logs");
    let file = std::fs::create_dir_all(&logs).ok().and_then(|_| {
        tracing_appender::rolling::Builder::new()
            .rotation(tracing_appender::rolling::Rotation::DAILY)
            .filename_prefix("memecam")
            .filename_suffix("log")
            .max_log_files(5)
            .build(&logs)
            .ok()
    });
    let (file_layer, guard) = match file {
        Some(appender) => {
            let (nb, guard) = tracing_appender::non_blocking(appender);
            (
                Some(
                    tracing_subscriber::fmt::layer()
                        .with_ansi(false)
                        .with_writer(nb),
                ),
                Some(guard),
            )
        }
        None => (None, None),
    };
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .try_init();
    guard
}

fn main() -> anyhow::Result<()> {
    let args = parse_args()?;
    if args.bench_overlay {
        return memecam::pipeline::bench::run_overlay_bench();
    }
    let data_dir = platform::data_dir();
    std::fs::create_dir_all(&data_dir).with_context(|| format!("create {}", data_dir.display()))?;
    let _log_guard = init_logging(&data_dir);
    tracing::info!(
        "MemeCam {} starting; data dir {}",
        env!("CARGO_PKG_VERSION"),
        data_dir.display()
    );

    // Single instance: a second launch asks the first one to come to front and exits.
    let activation_file = data_dir.join("activate.signal");
    let instance = single_instance::SingleInstance::new("memecam-app-instance").ok();
    if let Some(inst) = &instance {
        if !inst.is_single() {
            tracing::info!("another instance is running; activating it");
            let _ = std::fs::write(&activation_file, b"1");
            return Ok(());
        }
    }
    let _ = std::fs::remove_file(&activation_file);

    let config_path = data_dir.join("config.toml");
    let config = Config::load_or_default(&config_path);
    let library = MemeLibrary::open(&data_dir.join("memes"))?;

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).ok();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MemeCam")
        .with_inner_size([1320.0, 820.0])
        .with_min_inner_size([1100.0, 700.0])
        .with_drag_and_drop(true)
        // An alpha-capable GL config is chosen for the whole app at start-up;
        // the frameless mini menu needs it for its rounded corners.
        .with_transparent(true);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    // macOS: our own 48 px title bar with the native traffic lights on top of it.
    if cfg!(target_os = "macos") {
        viewport = viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let init = AppInit {
        config,
        config_path,
        data_dir,
        library,
        input: args.input,
        activation_file,
    };
    eframe::run_native(
        "MemeCam",
        options,
        Box::new(move |cc| {
            let app = MemeCamApp::new(cc, init)
                .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { e.into() })?;
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    drop(instance);
    Ok(())
}
