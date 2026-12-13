//! 帧语 FrameTale — Modern Desktop Video Editor
//!
//! 程序入口：初始化日志、启动 GPUI 原生窗口。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod core;
mod engine;
mod media;
mod project;
mod services;
mod timeline;
mod ui;
mod utils;

use tracing_subscriber::EnvFilter;

fn main() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("frametale=info,gpui=warn"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    tracing::info!(version = env!("CARGO_PKG_VERSION"), "帧语 FrameTale 启动");

    services::init_runtime();

    app::run();
}
