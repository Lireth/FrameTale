//! 剪辑引擎层。
//!
//! 当前包含：FFprobe 元数据探测、FFmpeg 缩略图提取、探测缓存、播放头推进
//! 与视频预览解码（硬件加速检测 / 帧缓存 / 预取 / 定位）。
//! 合成与导出将在后续阶段实现，未实现能力不会伪装成成功。

pub mod decoder;
pub mod playback;
pub mod probe;
pub mod probe_cache;
pub mod process;
pub mod thumbnail;
