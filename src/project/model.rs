//! 项目数据模型。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 项目文件结构版本，用于后续迁移。
///
/// - 版本 2：素材携带源文件状态（`missing` / `source_modified_ms`）。
/// - 版本 3：片段携带源素材入点（`source_in_ms`），支持裁剪与分割。
/// - 版本 4：片段携带音量（`volume`）与音频开关（`audio_enabled`），支持音频混合与音视频分离。
pub const PROJECT_SCHEMA_VERSION: u32 = 4;

/// 项目文件统一扩展名。
pub const PROJECT_EXTENSION: &str = "frametale";

/// 常用分辨率预设（宽, 高, 标签）。
pub const RESOLUTION_PRESETS: [(u32, u32, &str); 4] = [
    (1920, 1080, "1080p 横屏"),
    (3840, 2160, "4K UHD"),
    (1280, 720, "720p"),
    (1080, 1920, "1080p 竖屏"),
];

/// 常用帧率预设。
pub const FPS_PRESETS: [f64; 5] = [24.0, 25.0, 30.0, 50.0, 60.0];

/// 项目工程参数。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectSettings {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub sample_rate: u32,
    pub channels: u32,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 30.0,
            sample_rate: 48_000,
            channels: 2,
        }
    }
}

impl ProjectSettings {
    /// 画幅比例字符串，例如 `16:9`。
    pub fn aspect_ratio_label(&self) -> String {
        fn gcd(a: u32, b: u32) -> u32 {
            if b == 0 {
                a.max(1)
            } else {
                gcd(b, a % b)
            }
        }
        let divisor = gcd(self.width, self.height);
        format!("{}:{}", self.width / divisor, self.height / divisor)
    }

    /// 声道标签。
    pub fn channel_label(&self) -> String {
        match self.channels {
            1 => "单声道 1.0".to_string(),
            2 => "立体声 2.0".to_string(),
            n => format!("{n} 声道"),
        }
    }

    /// 采样率标签。
    pub fn sample_rate_label(&self) -> String {
        format!("{} kHz", self.sample_rate as f64 / 1000.0)
    }
}

/// 一个 FrameTale 项目。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub id: Uuid,
    pub name: String,
    /// 已保存到的文件路径；未保存时为 `None`。
    ///
    /// 该字段是运行期状态，不写入项目 JSON：项目被移动或复制后，
    /// 路径应以实际打开的文件位置为准。
    #[serde(skip)]
    pub path: Option<PathBuf>,
    pub settings: ProjectSettings,
    pub created_at_ms: u64,
    pub modified_at_ms: u64,
}

impl Project {
    /// 新建一个未命名项目。
    pub fn new(name: impl Into<String>) -> Self {
        Self::new_with(name, ProjectSettings::default())
    }

    /// 以指定工程参数新建项目。
    pub fn new_with(name: impl Into<String>, settings: ProjectSettings) -> Self {
        let now = crate::utils::clock::now_ms();
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            path: None,
            settings,
            created_at_ms: now,
            modified_at_ms: now,
        }
    }

    /// 项目画幅标签。
    pub fn resolution_label(&self) -> String {
        crate::utils::format::format_resolution(self.settings.width, self.settings.height)
    }
}
