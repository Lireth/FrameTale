//! 剪辑引擎层。
//!
//! 包含：FFprobe 元数据探测、FFmpeg 缩略图提取、探测缓存、播放头推进、
//! 视频预览解码（硬件加速检测 / 帧缓存 / 预取 / 定位）、
//! 时间线渲染计划（预览与导出共用语义）以及视频导出管线。

pub mod decoder;
pub mod export;
pub mod playback;
pub mod probe;
pub mod probe_cache;
pub mod process;
pub mod render_plan;
pub mod thumbnail;
