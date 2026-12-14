//! 服务层：项目与媒体业务流程。
//!
//! 阻塞型工作（系统文件对话框、ffprobe 子进程）统一放到 Tokio 的阻塞线程池，
//! 避免占用 UI 线程与 GPUI 的前台执行器。

pub mod export_service;
pub mod media_service;
pub mod project_service;
pub mod timeline_service;

use std::sync::OnceLock;

use tokio::runtime::Runtime;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// 初始化后台 Tokio 运行时（在 `main` 中调用一次）。
pub fn init_runtime() {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("frametale-worker")
            .enable_all()
            .build()
            .expect("Tokio 运行时创建失败")
    });
}

/// 获取后台运行时。
pub fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("frametale-worker")
            .enable_all()
            .build()
            .expect("Tokio 运行时创建失败")
    })
}
