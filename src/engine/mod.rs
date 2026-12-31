//! 引擎模块：播放时钟、片段解析、帧缓存、FFmpeg 解码、音频输出与预览运行时。
//!
//! 本模块只依赖纯逻辑与系统/外部进程能力，不引入 GPUI 渲染类型；
//! 画面呈现由 `src/ui/preview.rs` 通过 `RenderImage` 完成。

pub mod audio;
pub mod decoder;
pub mod frame_cache;
pub mod playback;
pub mod resolve;
pub mod runtime;
