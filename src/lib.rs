//! keyboard-typer 的 Rust 重写：库入口。
//!
//! 纯逻辑模块（constants / keymap / model / script / settings / persist / preview / events）
//! 不依赖 egui 或 windows，可在任意平台单独测试。

pub mod app;
pub mod backend;
pub mod constants;
pub mod engine;
pub mod events;
pub mod hotkeys;
pub mod keymap;
pub mod model;
pub mod persist;
pub mod preview;
pub mod script;
pub mod settings;
pub mod ui;
pub mod win32_input;
pub mod win32_window;

pub use constants::*;
