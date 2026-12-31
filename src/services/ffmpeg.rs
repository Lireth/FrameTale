//! FFmpeg / FFprobe 外部工具检测与探测封装。

use std::path::Path;
use std::process::Command;

use crate::media::probe::{self, MediaProbe};

/// 单个外部工具的检测结果。
#[derive(Clone, Debug, Default)]
pub struct ToolInfo {
    pub available: bool,
    pub binary: String,
    pub location: Option<String>,
    pub version: Option<String>,
    pub error: Option<String>,
}

impl ToolInfo {
    /// 简短版本号（去掉构建后缀）：`7.1.1-full_build` -> `7.1.1`。
    pub fn short_version(&self) -> Option<String> {
        self.version
            .as_deref()
            .map(|v| v.split('-').next().unwrap_or(v).to_string())
    }

    /// 简短展示：`v7.1.1`、`已就绪` 或 `未找到`。
    pub fn short_status(&self) -> String {
        match (&self.available, self.short_version()) {
            (true, Some(v)) => format!("v{v}"),
            (true, None) => "已就绪".to_string(),
            (false, _) => "未找到".to_string(),
        }
    }
}

/// 服务状态：FFmpeg 与 FFprobe。
#[derive(Clone, Debug, Default)]
pub struct ServiceStatus {
    pub ffmpeg: ToolInfo,
    pub ffprobe: ToolInfo,
}

impl ServiceStatus {
    /// 同步检测本机 `ffmpeg` / `ffprobe`（启动时调用一次）。
    pub fn detect() -> Self {
        Self {
            ffmpeg: detect_tool("ffmpeg"),
            ffprobe: detect_tool("ffprobe"),
        }
    }

    pub fn ffprobe_binary(&self) -> &str {
        &self.ffprobe.binary
    }

    pub fn ffmpeg_binary(&self) -> &str {
        &self.ffmpeg.binary
    }
}

fn detect_tool(binary: &str) -> ToolInfo {
    let mut info = ToolInfo {
        binary: binary.to_string(),
        ..Default::default()
    };

    match Command::new(binary).arg("-version").output() {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let first_line = stdout.lines().next().unwrap_or_default();
            // 形如 "ffmpeg version 7.1.1-full_build ..." 或 "ffprobe version 7.1.1 ..."
            let version = first_line
                .split_whitespace()
                .skip_while(|token| *token != "version")
                .nth(1)
                .map(str::to_string);
            info.available = true;
            info.version = version;
            info.location = locate_binary(binary);
        }
        Ok(output) => {
            info.error = Some(format!("退出码 {:?}", output.status.code()));
        }
        Err(err) => {
            info.error = Some(err.to_string());
        }
    }

    info
}

/// 通过 `where` 命令定位可执行文件完整路径。
fn locate_binary(binary: &str) -> Option<String> {
    let output = Command::new("where").arg(binary).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .next()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
}

/// 在 Tokio 运行时中异步探测媒体文件。
pub async fn probe_media(ffprobe_bin: &str, path: &Path) -> anyhow::Result<MediaProbe> {
    probe::probe_file(ffprobe_bin, path).await
}
