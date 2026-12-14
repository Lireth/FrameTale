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

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::EnvFilter;

/// 日志文件上限：超过即清空重写，避免长期运行无限增长。
const LOG_FILE_LIMIT: u64 = 4 * 1024 * 1024;

fn main() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("frametale=info,gpui=warn"));

    // 正式构建没有控制台，日志同时写文件，便于用户反馈问题时取证。
    let log_path = log_file_path();
    let writer = log_path.as_ref().and_then(|path| FileWriter::open(path));

    match writer {
        Some(writer) => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_target(false)
                .with_ansi(false)
                .with_writer(writer)
                .init();
        }
        None => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_target(false)
                .init();
        }
    }

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        log = ?log_path,
        "FrameTale Video Editor 启动"
    );

    services::init_runtime();

    app::run();
}

/// 日志文件位置：`%LOCALAPPDATA%\FrameTale\frametale.log`。
fn log_file_path() -> Option<PathBuf> {
    let dir = utils::paths::local_app_dir();
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("frametale.log"))
}

/// 简单的文件日志写入器（多个线程共享一个追加句柄）。
struct FileWriter {
    file: Arc<Mutex<std::fs::File>>,
}

impl FileWriter {
    fn open(path: &PathBuf) -> Option<Self> {
        if std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0) > LOG_FILE_LIMIT {
            let _ = std::fs::remove_file(path);
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        Some(Self {
            file: Arc::new(Mutex::new(file)),
        })
    }
}

impl<'a> MakeWriter<'a> for FileWriter {
    type Writer = FileGuard;

    fn make_writer(&'a self) -> Self::Writer {
        FileGuard {
            file: self.file.clone(),
        }
    }
}

struct FileGuard {
    file: Arc<Mutex<std::fs::File>>,
}

impl Write for FileGuard {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self.file.lock() {
            Ok(mut file) => file.write(buffer),
            Err(_) => Ok(buffer.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self.file.lock() {
            Ok(mut file) => file.flush(),
            Err(_) => Ok(()),
        }
    }
}
