//! 项目数据模型。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 项目文件结构版本，用于后续迁移。
pub const PROJECT_SCHEMA_VERSION: u32 = 1;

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
    pub path: Option<PathBuf>,
    pub settings: ProjectSettings,
    pub created_at_ms: u64,
    pub modified_at_ms: u64,
}

impl Project {
    /// 新建一个未命名项目。
    pub fn new(name: impl Into<String>) -> Self {
        let now = crate::utils::clock::now_ms();
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            path: None,
            settings: ProjectSettings::default(),
            created_at_ms: now,
            modified_at_ms: now,
        }
    }

    /// 项目画幅标签。
    pub fn resolution_label(&self) -> String {
        crate::utils::format::format_resolution(self.settings.width, self.settings.height)
    }
}
