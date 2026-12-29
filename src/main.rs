//! FrameTale 帧语 —— Windows 原生桌面视频剪辑软件（GPUI）。
//!
//! 入口：初始化日志与 Tokio 运行时，检测 FFmpeg / FFprobe，打开原生窗口并挂载根视图。

// 发布构建不弹出控制台窗口；调试构建保留控制台以便查看日志。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod core;
mod engine;
mod media;
mod project;
mod services;
mod timeline;
mod ui;
mod utils;

use gpui::prelude::*;
use gpui::*;
use gpui_platform::application;

use crate::assets::Assets;
use crate::services::ffmpeg::ServiceStatus;
use crate::ui::app::{FrameTaleApp, register_key_bindings};

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// 初始窗口边界：设计基准 1440 × 900（GPUI 逻辑像素），按主显示器可见区域（不含任务栏）收缩并居中。
fn initial_window_bounds(cx: &App) -> Bounds<Pixels> {
    let mut w = 1440.0_f32;
    let mut h = 900.0_f32;
    let mut origin = point(px(0.0), px(0.0));

    if let Some(disp) = cx.primary_display() {
        let visible = disp.visible_bounds();
        let dw = visible.size.width.as_f32();
        let dh = visible.size.height.as_f32();
        if dw > 0.0 {
            w = w.min(dw * 0.96);
        }
        if dh > 0.0 {
            h = h.min(dh * 0.96);
        }
        w = w.max(960.0);
        h = h.max(600.0);
        origin = point(
            px(visible.origin.x.as_f32() + (dw - w) / 2.0),
            px(visible.origin.y.as_f32() + (dh - h) / 2.0),
        );
    }

    Bounds {
        origin,
        size: size(px(w), px(h)),
    }
}

fn main() {
    init_logging();

    // Tokio 运行时：用于后台 FFprobe 探测与项目文件读写
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .thread_name("frametale-worker")
        .build()
        .expect("无法创建 Tokio 运行时");
    let tokio_handle = runtime.handle().clone();

    // 启动时同步检测本机 FFmpeg / FFprobe
    let services = ServiceStatus::detect();
    tracing::info!(
        ffmpeg = %services.ffmpeg.short_status(),
        ffprobe = %services.ffprobe.short_status(),
        "外部工具检测完成"
    );

    let services_for_app = services.clone();
    let tokio_for_app = tokio_handle.clone();

    application().with_assets(Assets).run(move |cx: &mut App| {
        register_key_bindings(cx);

        let bounds = initial_window_bounds(cx);

        let services_for_window = services_for_app.clone();
        let tokio_for_window = tokio_for_app.clone();

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("FrameTale 帧语".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(960.0), px(600.0))),
                window_background: WindowBackgroundAppearance::Opaque,
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| {
                    FrameTaleApp::new(services_for_window.clone(), tokio_for_window.clone(), cx)
                });
                let root_focus = view.read(cx).focus_root.clone();
                window.focus(&root_focus, cx);
                view
            },
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });

    // 应用退出后运行时随栈帧释放
    drop(runtime);
}
