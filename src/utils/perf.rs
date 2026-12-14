//! 轻量性能采样（仅在 `FRAMETALE_PERF_LOG=1` 时启用）。
//!
//! 只做一件事：记录主线程 `render()` 的真实耗时，并周期性写入
//! `%LOCALAPPDATA%\FrameTale\perf.log`。用于发布前的性能验收，
//! 关闭时不产生任何分配、文件 IO 或额外分支开销。

use std::cell::Cell;
use std::io::Write;
use std::time::Duration;

thread_local! {
    static STATS: Cell<Stats> = const { Cell::new(Stats::EMPTY) };
}

#[derive(Clone, Copy)]
struct Stats {
    frames: u64,
    total_us: u64,
    max_us: u64,
    slow_frames: u64,
}

impl Stats {
    const EMPTY: Self = Self {
        frames: 0,
        total_us: 0,
        max_us: 0,
        slow_frames: 0,
    };
}

/// 是否启用采样（环境变量在进程内缓存）。
pub fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("FRAMETALE_PERF_LOG")
            .map(|value| value != "0" && !value.is_empty())
            .unwrap_or(false)
    })
}

/// 采样一次渲染耗时；每 120 帧输出一行统计。
pub fn record_render(duration: Duration) {
    if !enabled() {
        return;
    }
    let micros = duration.as_micros() as u64;
    let stats = STATS.with(|cell| {
        let mut stats = cell.get();
        stats.frames += 1;
        stats.total_us += micros;
        stats.max_us = stats.max_us.max(micros);
        // 16.7ms 是一帧 60fps 的预算；超过即视为掉帧。
        if micros > 16_700 {
            stats.slow_frames += 1;
        }
        cell.set(stats);
        stats
    });

    if stats.frames % 120 == 0 {
        append_line(&format!(
            "render frames={} avg={:.2}ms max={:.2}ms slow(>16.7ms)={}",
            stats.frames,
            stats.total_us as f64 / stats.frames as f64 / 1000.0,
            stats.max_us as f64 / 1000.0,
            stats.slow_frames
        ));
    }
}

/// 当前采样结果：`(帧数, 平均毫秒, 最大毫秒, 慢帧数)`。
#[allow(dead_code)]
pub fn snapshot() -> (u64, f64, f64, u64) {
    let stats = STATS.with(|cell| cell.get());
    let average = if stats.frames == 0 {
        0.0
    } else {
        stats.total_us as f64 / stats.frames as f64 / 1000.0
    };
    (
        stats.frames,
        average,
        stats.max_us as f64 / 1000.0,
        stats.slow_frames,
    )
}

/// 写入一行采样日志（追加）。启动时清空一次，避免多次运行混在一起。
pub fn append_line(line: &str) {
    let dir = crate::utils::paths::local_app_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("perf.log");
    if std::env::var_os("FRAMETALE_PERF_TRUNCATE").is_some() {
        let _ = std::fs::write(&path, b"");
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{line}");
    }
}
