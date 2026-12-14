//! 剪辑引擎层。
//!
//! 本阶段包含：FFprobe 元数据探测、FFmpeg 缩略图提取、探测缓存、播放头推进。
//! 真正的解码 / 合成 / 导出将在后续阶段实现，未实现能力不会伪装成成功。

pub mod playback;
pub mod probe;
pub mod probe_cache;
pub mod process;
pub mod thumbnail;
