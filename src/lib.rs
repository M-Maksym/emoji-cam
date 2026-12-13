//! MemeCam: webcam → emotion/gesture detection → meme overlay → virtual camera.
//!
//! The binary (`src/main.rs`) wires these modules together; they live in a
//! library crate so integration tests and benchmarks can reach them.

pub mod app;
pub mod config;
pub mod detect;
pub mod frame;
pub mod i18n;
pub mod imgops;
pub mod memes;
pub mod pipeline;
pub mod platform;
pub mod selector;
pub mod stats;
