//! FFmpeg 缩略图提取与磁盘缓存。
//!
//! 缩略图在后台线程生成，缓存键由「规范化路径 + 文件大小 + 修改时间」组成，
//! 因此：
//! - 同一文件重复导入 / 重新打开项目时不会再次解码；
//! - 源文件被替换（大小或时间变化）时会生成新的缓存文件，不会显示旧画面。
//!
//! 找不到 ffmpeg 时明确返回错误或不生成，UI 回退为类型图标，不伪造画面。

use std::path::{Path, PathBuf};

use crate::engine::process::{find_in_path, first_line, hidden_command};
use crate::media::model::MediaKind;
use crate::utils::paths::{local_app_dir, normalize_key};

/// 缩略图宽度（像素），高度按比例自动计算。
pub const THUMB_WIDTH: u32 = 320;

/// 已检测到的 ffmpeg。
#[derive(Clone, Debug)]
pub struct Ffmpeg {
    pub path: PathBuf,
}

impl Ffmpeg {
    /// 在常见位置查找 ffmpeg。
    pub fn detect() -> Option<Self> {
        let mut candidates: Vec<PathBuf> = Vec::new();

        if let Some(from_env) = std::env::var_os("FRAMETALE_FFMPEG") {
            let path = PathBuf::from(from_env);
            if path.is_file() {
                candidates.push(path);
            } else {
                tracing::warn!(
                    path = %path.display(),
                    "FRAMETALE_FFMPEG 指向的文件不存在，将回退到自动查找"
                );
            }
        }

        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("ffmpeg.exe"));
                candidates.push(dir.join("tools").join("ffmpeg.exe"));
            }
        }

        candidates.push(PathBuf::from("ffmpeg.exe"));
        candidates.push(PathBuf::from("tools").join("ffmpeg.exe"));

        for candidate in candidates {
            if !candidate.is_file() {
                continue;
            }
            if verify(&candidate) {
                return Some(Self { path: candidate });
            }
        }

        let from_path = find_in_path("ffmpeg")?;
        if verify(&from_path) {
            Some(Self { path: from_path })
        } else {
            None
        }
    }

    /// 为素材生成一张缩略图到 `target`。
    ///
    /// 视频取时长的 10%（最多 3 秒）处的一帧；图片直接缩放；
    /// 音频尝试提取内嵌封面，没有封面则视为失败。
    pub fn generate(
        &self,
        source: &Path,
        kind: MediaKind,
        duration_ms: Option<i64>,
        target: &Path,
    ) -> Result<(), String> {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("创建缓存目录失败：{error}"))?;
        }

        // 先写临时文件，成功后再替换，避免 UI 读到半张图。
        // 临时文件必须保留 .png 扩展名，ffmpeg 依据扩展名选择输出编码器。
        let partial = target.with_extension("part.png");
        let _ = std::fs::remove_file(&partial);

        let mut command = hidden_command(&self.path);
        command
            .arg("-nostdin")
            .arg("-hide_banner")
            .arg("-loglevel")
            .arg("error")
            .arg("-y");

        if kind == MediaKind::Video {
            let seek_ms = duration_ms.unwrap_or(0).max(0) / 10;
            let seek_ms = seek_ms.min(3_000);
            if seek_ms > 0 {
                command
                    .arg("-ss")
                    .arg(format!("{:.3}", seek_ms as f64 / 1000.0));
            }
        }

        command.arg("-i").arg(source);

        if kind == MediaKind::Audio {
            // 只有封面流时才可能得到图像
            command.arg("-map").arg("0:v:0").arg("-an");
        }

        command
            .arg("-frames:v")
            .arg("1")
            .arg("-vf")
            .arg(format!("scale={THUMB_WIDTH}:-2"))
            .arg(&partial);

        let output = command
            .output()
            .map_err(|error| format!("无法运行 ffmpeg：{error}"))?;

        if !output.status.success() || !partial.is_file() {
            let _ = std::fs::remove_file(&partial);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = first_line(&stderr);
            return Err(if detail.is_empty() {
                "ffmpeg 未能生成缩略图".to_string()
            } else {
                format!("ffmpeg 生成缩略图失败：{detail}")
            });
        }

        std::fs::rename(&partial, target).map_err(|error| {
            let _ = std::fs::remove_file(&partial);
            format!("写入缩略图失败：{error}")
        })
    }
}

fn verify(binary: &Path) -> bool {
    hidden_command(binary)
        .arg("-version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// 缩略图缓存目录：`%LOCALAPPDATA%\FrameTale\thumbnails`。
pub fn cache_dir() -> PathBuf {
    local_app_dir().join("thumbnails")
}

/// 依据源文件状态生成稳定缓存键。
pub fn cache_key(source: &Path, size: u64, modified_ms: u64) -> String {
    let mut hash = FNV_OFFSET;
    let key = normalize_key(source);
    for byte in key.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    for byte in size.to_le_bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    for byte in modified_ms.to_le_bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

/// 缓存键对应的缩略图文件。
pub fn cache_path(key: &str) -> PathBuf {
    cache_dir().join(format!("{key}.png"))
}

/// 已存在的缓存缩略图。
pub fn cached_path(source: &Path, size: u64, modified_ms: u64) -> Option<PathBuf> {
    let path = cache_path(&cache_key(source, size, modified_ms));
    path.is_file().then_some(path)
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_is_stable_and_sensitive() {
        let path = PathBuf::from(r"D:\素材\海边日落.mp4");
        let first = cache_key(&path, 1024, 1_700_000_000_000);
        let second = cache_key(&path, 1024, 1_700_000_000_000);
        assert_eq!(first, second);
        assert_eq!(first.len(), 16);

        // 大小或时间变化会产生不同缓存
        assert_ne!(first, cache_key(&path, 1025, 1_700_000_000_000));
        assert_ne!(first, cache_key(&path, 1024, 1_700_000_000_001));
        // Windows 路径大小写不敏感
        let upper = PathBuf::from(r"d:\素材\海边日落.MP4");
        assert_eq!(first, cache_key(&upper, 1024, 1_700_000_000_000));
    }

    #[test]
    fn cache_path_lives_in_thumbnail_dir() {
        let path = cache_path("0123456789abcdef");
        assert_eq!(
            path.parent(),
            Some(cache_dir().as_path()),
            "缩略图必须放在统一缓存目录"
        );
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("0123456789abcdef.png")
        );
    }
}
